//! Player integrato: logica pura + motore sidecar FFmpeg.
//!
//! Architettura (docs/player.md, ADR 0003):
//! - Video: processo FFmpeg separato, pipe rawvideo RGBA a fps costante
//!   (min(sorgente, 30)), lato lungo <= 1280. Thread lettore con coda
//!   limitata (3 frame): la pipe stessa fa da backpressure.
//! - Audio: secondo processo FFmpeg, PCM f32le stereo verso un ring
//!   buffer; l'output nativo (cpal) vive nell'app desktop e consuma da
//!   [`AudioTap`]. Il clock master e' il numero di campioni consumati
//!   dal device; senza device (o senza traccia audio) si usa il wall
//!   clock. Mai unwrap su device: su CI senza endpoint audio il player
//!   resta funzionante in muto.
//! - Pausa/seek/cambio velocita': i sidecar vengono terminati e
//!   riavviati alla nuova posizione (kill + wait, niente zombie).
//!   Volume e muto agiscono sul gain condiviso, senza riavvio.
//!
//! Nessuna libreria GPL/LGPL linkata: FFmpeg solo come processo.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::{MediaError, probe, tools};

/// Velocita' selezionabili in UI.
pub const SPEEDS: [f64; 5] = [0.5, 1.0, 1.25, 1.5, 2.0];
/// Fps massimo del pipe video: oltre, CPU e banda pipe non reggono in
/// modo affidabile su hardware modesto (limite dichiarato).
pub const MAX_FPS: f64 = 30.0;
/// Lato lungo massimo dei frame video decodificati.
pub const MAX_LONG_SIDE: u32 = 1280;
/// Frame in coda tra thread lettore e UI.
const FRAME_QUEUE: usize = 3;
/// Secondi di PCM nel ring buffer audio prima del backpressure.
const AUDIO_BUFFER_SECS: usize = 2;

/// Playlist di percorsi riproducibili con indice corrente. Logica pura.
#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    items: Vec<PathBuf>,
    index: usize,
}

impl Playlist {
    pub fn new(items: Vec<PathBuf>, index: usize) -> Self {
        let index = if items.is_empty() {
            0
        } else {
            index.min(items.len() - 1)
        };
        Self { items, index }
    }
    pub fn current(&self) -> Option<&Path> {
        self.items.get(self.index).map(PathBuf::as_path)
    }
    pub fn index(&self) -> usize {
        self.index
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn has_next(&self) -> bool {
        self.index + 1 < self.items.len()
    }
    pub fn has_prev(&self) -> bool {
        self.index > 0
    }
    /// Avanza al successivo; `None` se era l'ultimo (fine playlist).
    pub fn next_item(&mut self) -> Option<&Path> {
        if self.has_next() {
            self.index += 1;
            self.current()
        } else {
            None
        }
    }
    pub fn prev_item(&mut self) -> Option<&Path> {
        if self.has_prev() {
            self.index -= 1;
            self.current()
        } else {
            None
        }
    }
}

/// Seek limitato a [0, durata]. Durata ignota (<=0): solo limite basso.
pub fn clamp_seek(position_secs: f64, duration_secs: f64) -> f64 {
    let pos = position_secs.max(0.0);
    if duration_secs > 0.0 {
        pos.min(duration_secs)
    } else {
        pos
    }
}

/// Timestamp media dell'ennesimo frame del pipe (fps costante).
pub fn frame_timestamp(start_secs: f64, frame_index: u64, fps: f64) -> f64 {
    if fps <= 0.0 {
        return start_secs;
    }
    start_secs + frame_index as f64 / fps
}

/// Fps di output: sorgente limitata a [`MAX_FPS`], default 30 se ignota.
pub fn output_fps(source_fps: Option<f64>) -> f64 {
    match source_fps {
        Some(f) if f > 0.0 => f.min(MAX_FPS),
        _ => MAX_FPS,
    }
}

/// Dimensioni frame con lato lungo <= `max_long`, rapporto conservato,
/// minimo 2 px per lato. Nessun upscale.
pub fn scaled_dims(width: u32, height: u32, max_long: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (2, 2);
    }
    let long = width.max(height);
    if long <= max_long {
        return (width, height);
    }
    let scale = max_long as f64 / long as f64;
    (
        ((width as f64 * scale).round() as u32).max(2),
        ((height as f64 * scale).round() as u32).max(2),
    )
}

/// "30000/1001" -> 29.97; "0/0" o malformato -> None.
pub fn parse_frame_rate(raw: Option<&str>) -> Option<f64> {
    let raw = raw?;
    let (num, den) = raw.split_once('/')?;
    let num: f64 = num.trim().parse().ok()?;
    let den: f64 = den.trim().parse().ok()?;
    if den == 0.0 || num <= 0.0 {
        None
    } else {
        Some(num / den)
    }
}

/// Stato puro del player (niente processi, niente clock di sistema).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerState {
    pub playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub speed: f64,
    pub volume: f32,
    pub muted: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            playing: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            speed: 1.0,
            volume: 0.8,
            muted: false,
        }
    }
}

impl PlayerState {
    pub fn seek_to(&mut self, position_secs: f64) {
        self.position_secs = clamp_seek(position_secs, self.duration_secs);
    }
    pub fn seek_by(&mut self, delta_secs: f64) {
        self.seek_to(self.position_secs + delta_secs);
    }
    /// Accetta solo le velocita' dichiarate in [`SPEEDS`].
    pub fn set_speed(&mut self, speed: f64) -> bool {
        if SPEEDS.iter().any(|s| (s - speed).abs() < f64::EPSILON) {
            self.speed = speed;
            true
        } else {
            false
        }
    }
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if self.volume > 0.0 {
            self.muted = false;
        }
    }
    /// Gain effettivo applicato ai campioni PCM.
    pub fn gain(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }
    pub fn at_end(&self) -> bool {
        self.duration_secs > 0.0 && self.position_secs >= self.duration_secs - 0.05
    }
}

/// Informazioni sul file aperto (da ffprobe sidecar).
#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub duration_secs: f64,
    pub has_video: bool,
    pub has_audio: bool,
    pub width: u32,
    pub height: u32,
    pub source_fps: Option<f64>,
}

impl MediaInfo {
    pub fn output_fps(&self) -> f64 {
        output_fps(self.source_fps)
    }
    pub fn frame_dims(&self) -> (u32, u32) {
        scaled_dims(self.width, self.height, MAX_LONG_SIDE)
    }
}

/// Un frame video RGBA decodificato dal sidecar.
#[derive(Debug, Clone)]
pub struct Frame {
    pub timestamp_secs: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct AudioShared {
    queue: Mutex<VecDeque<f32>>,
    consumed_frames: AtomicU64,
    gain_bits: AtomicU32,
    muted: AtomicBool,
    eof: AtomicBool,
    active: AtomicBool,
}

/// Estremita' audio condivisa tra motore (produttore PCM) e callback
/// del device di output nell'app desktop (consumatore). Clone economico.
#[derive(Clone)]
pub struct AudioTap {
    shared: Arc<AudioShared>,
}

impl Default for AudioTap {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioTap {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(AudioShared {
                queue: Mutex::new(VecDeque::new()),
                consumed_frames: AtomicU64::new(0),
                gain_bits: AtomicU32::new(0.8f32.to_bits()),
                muted: AtomicBool::new(false),
                eof: AtomicBool::new(false),
                active: AtomicBool::new(false),
            }),
        }
    }

    fn reset(&self, gain: f32, muted: bool) {
        if let Ok(mut q) = self.shared.queue.lock() {
            q.clear();
        }
        self.shared.consumed_frames.store(0, Ordering::Relaxed);
        self.shared.eof.store(false, Ordering::Relaxed);
        self.shared.active.store(true, Ordering::Relaxed);
        self.set_gain(gain, muted);
    }

    fn deactivate(&self) {
        self.shared.active.store(false, Ordering::Relaxed);
        if let Ok(mut q) = self.shared.queue.lock() {
            q.clear();
        }
    }

    pub fn set_gain(&self, gain: f32, muted: bool) {
        self.shared
            .gain_bits
            .store(gain.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    /// Frame stereo consumati dal device dall'ultimo reset: clock master.
    pub fn consumed_frames(&self) -> u64 {
        self.shared.consumed_frames.load(Ordering::Relaxed)
    }

    fn queued_samples(&self) -> usize {
        self.shared.queue.lock().map(|q| q.len()).unwrap_or(0)
    }

    fn push(&self, samples: &[f32]) {
        if let Ok(mut q) = self.shared.queue.lock() {
            q.extend(samples.iter().copied());
        }
    }

    fn set_eof(&self) {
        self.shared.eof.store(true, Ordering::Relaxed);
    }

    /// Riempie il buffer del device (interleaved, `channels` canali)
    /// dal ring stereo applicando volume/muto. Underrun: silenzio.
    /// I frame di silenzio contano nel clock solo a EOF (coda audio
    /// finita), cosi' la posizione raggiunge la durata e il brano
    /// avanza; in underrun transitorio il clock si ferma invece di
    /// scappare avanti rispetto all'audio reale.
    pub fn fill(&self, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let gain = if self.shared.muted.load(Ordering::Relaxed) {
            0.0
        } else {
            f32::from_bits(self.shared.gain_bits.load(Ordering::Relaxed))
        };
        let active = self.shared.active.load(Ordering::Relaxed);
        let eof = self.shared.eof.load(Ordering::Relaxed);
        let frames = out.len() / channels;
        let mut real_frames = 0u64;
        if active {
            if let Ok(mut q) = self.shared.queue.lock() {
                for f in 0..frames {
                    let base = f * channels;
                    if q.len() >= 2 {
                        let l = q.pop_front().unwrap_or(0.0) * gain;
                        let r = q.pop_front().unwrap_or(0.0) * gain;
                        real_frames += 1;
                        match channels {
                            1 => out[base] = (l + r) * 0.5,
                            _ => {
                                out[base] = l;
                                out[base + 1] = r;
                                for c in 2..channels {
                                    out[base + c] = 0.0;
                                }
                            }
                        }
                    } else {
                        for c in 0..channels {
                            out[base + c] = 0.0;
                        }
                    }
                }
            } else {
                out.fill(0.0);
            }
        } else {
            out.fill(0.0);
        }
        if active {
            let counted = if eof { frames as u64 } else { real_frames };
            self.shared
                .consumed_frames
                .fetch_add(counted, Ordering::Relaxed);
        }
    }
}

/// Motore di riproduzione: processi sidecar + clock + stato puro.
/// L'output audio fisico e' dell'app desktop (cpal); qui si produce
/// PCM e si dichiara se un device esiste (`audio_device`).
pub struct PlayerEngine {
    pub state: PlayerState,
    info: Option<MediaInfo>,
    path: Option<PathBuf>,
    audio: AudioTap,
    sample_rate: u32,
    audio_device: bool,
    video_child: Option<Child>,
    audio_child: Option<Child>,
    frame_rx: Option<Receiver<Frame>>,
    pending_frame: Option<Frame>,
    threads: Vec<std::thread::JoinHandle<()>>,
    stop_flag: Arc<AtomicBool>,
    started_at: Option<Instant>,
    start_position_secs: f64,
}

impl PlayerEngine {
    pub fn new(audio: AudioTap, sample_rate: u32, audio_device: bool) -> Self {
        Self {
            state: PlayerState::default(),
            info: None,
            path: None,
            audio,
            sample_rate: if sample_rate == 0 {
                48_000
            } else {
                sample_rate
            },
            audio_device,
            video_child: None,
            audio_child: None,
            frame_rx: None,
            pending_frame: None,
            threads: Vec::new(),
            stop_flag: Arc::new(AtomicBool::new(true)),
            started_at: None,
            start_position_secs: 0.0,
        }
    }

    pub fn info(&self) -> Option<&MediaInfo> {
        self.info.as_ref()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// True se il clock master e' il device audio (sincronia migliore);
    /// false = wall clock (nessun device o nessuna traccia audio).
    pub fn audio_clock(&self) -> bool {
        self.audio_device && self.info.as_ref().is_some_and(|i| i.has_audio)
    }

    /// Apre un file (probe sidecar) in pausa a posizione 0.
    pub fn open(&mut self, path: &Path) -> Result<&MediaInfo, MediaError> {
        self.stop_sidecars();
        let probed = probe(path)?;
        let video = probed.video_stream();
        let info = MediaInfo {
            duration_secs: probed.duration_secs().unwrap_or(0.0),
            has_video: video.is_some(),
            has_audio: probed.streams.iter().any(|s| s.codec_type == "audio"),
            width: video.and_then(|s| s.width).unwrap_or(0),
            height: video.and_then(|s| s.height).unwrap_or(0),
            source_fps: video.and_then(|s| parse_frame_rate(s.avg_frame_rate.as_deref())),
        };
        if !info.has_video && !info.has_audio {
            return Err(MediaError::Player(format!(
                "nessuna traccia audio/video in {}",
                path.display()
            )));
        }
        self.state.position_secs = 0.0;
        self.state.duration_secs = info.duration_secs;
        self.state.playing = false;
        self.path = Some(path.to_path_buf());
        self.info = Some(info);
        Ok(self.info.as_ref().expect("info appena impostata"))
    }

    /// Posizione corrente secondo il clock attivo.
    pub fn position(&self) -> f64 {
        if !self.state.playing {
            return self.state.position_secs;
        }
        let pos = if self.audio_clock() {
            // atempo accorcia/allunga il PCM: i campioni consumati sono
            // tempo reale, il tempo media avanza di speed volte tanto.
            self.start_position_secs
                + self.audio.consumed_frames() as f64 / self.sample_rate as f64 * self.state.speed
        } else if let Some(started) = self.started_at {
            self.start_position_secs + started.elapsed().as_secs_f64() * self.state.speed
        } else {
            self.state.position_secs
        };
        clamp_seek(pos, self.state.duration_secs)
    }

    pub fn play(&mut self) -> Result<(), MediaError> {
        if self.state.playing {
            return Ok(());
        }
        let pos = if self.state.at_end() {
            0.0
        } else {
            self.state.position_secs
        };
        self.start_at(pos)
    }

    pub fn pause(&mut self) {
        if self.state.playing {
            self.state.position_secs = self.position();
        }
        self.state.playing = false;
        self.stop_sidecars();
    }

    pub fn toggle(&mut self) -> Result<(), MediaError> {
        if self.state.playing {
            self.pause();
            Ok(())
        } else {
            self.play()
        }
    }

    pub fn seek_to(&mut self, position_secs: f64) -> Result<(), MediaError> {
        let was_playing = self.state.playing;
        self.state.seek_to(position_secs);
        if was_playing {
            self.start_at(self.state.position_secs)
        } else {
            Ok(())
        }
    }

    pub fn seek_by(&mut self, delta_secs: f64) -> Result<(), MediaError> {
        let target = self.position() + delta_secs;
        self.seek_to(target)
    }

    pub fn set_speed(&mut self, speed: f64) -> Result<(), MediaError> {
        if !self.state.set_speed(speed) {
            return Ok(());
        }
        if self.state.playing {
            let pos = self.position();
            self.state.position_secs = pos;
            self.start_at(pos)?;
        }
        Ok(())
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.state.set_volume(volume);
        self.audio.set_gain(self.state.volume, self.state.muted);
    }

    pub fn toggle_muted(&mut self) {
        self.state.muted = !self.state.muted;
        self.audio.set_gain(self.state.volume, self.state.muted);
    }

    /// Fine brano: posizione a durata mentre era in riproduzione.
    pub fn ended(&self) -> bool {
        self.state.playing
            && self.state.duration_secs > 0.0
            && self.position() >= self.state.duration_secs - 0.05
    }

    /// Frame piu' recente dovuto secondo il clock (gli altri vengono
    /// scartati: meglio saltare che accumulare ritardo). `None` se il
    /// prossimo frame non e' ancora dovuto o non c'e' video.
    pub fn poll_frame(&mut self) -> Option<Frame> {
        let now = self.position();
        let mut due: Option<Frame> = None;
        if let Some(pending) = self.pending_frame.take() {
            if pending.timestamp_secs <= now + 0.001 {
                due = Some(pending);
            } else {
                self.pending_frame = Some(pending);
                return None;
            }
        }
        if let Some(rx) = &self.frame_rx {
            while let Ok(frame) = rx.try_recv() {
                if frame.timestamp_secs <= now + 0.001 {
                    due = Some(frame);
                } else {
                    self.pending_frame = Some(frame);
                    break;
                }
            }
        }
        due
    }

    /// Frame singolo a un timestamp (pausa/seek da fermo, screenshot
    /// deterministico): FFmpeg sidecar sincrono, RGBA grezzo.
    pub fn still_frame(&self, position_secs: f64) -> Option<Frame> {
        let info = self.info.as_ref()?;
        let path = self.path.as_ref()?;
        if !info.has_video {
            return None;
        }
        let (w, h) = info.frame_dims();
        let pos = clamp_seek(position_secs, info.duration_secs);
        let out = Command::new(tools::resolve(tools::Tool::Ffmpeg))
            .args(["-v", "error", "-ss", &format!("{pos:.3}"), "-i"])
            .arg(path)
            .args([
                "-an",
                "-frames:v",
                "1",
                "-vf",
                &format!("scale={w}:{h}"),
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "pipe:1",
            ])
            .output()
            .ok()?;
        let expected = w as usize * h as usize * 4;
        if !out.status.success() || out.stdout.len() < expected {
            return None;
        }
        Some(Frame {
            timestamp_secs: pos,
            width: w,
            height: h,
            rgba: out.stdout[..expected].to_vec(),
        })
    }

    fn start_at(&mut self, position_secs: f64) -> Result<(), MediaError> {
        self.stop_sidecars();
        let info = self
            .info
            .clone()
            .ok_or_else(|| MediaError::Player("nessun file aperto".into()))?;
        let path = self
            .path
            .clone()
            .ok_or_else(|| MediaError::Player("nessun file aperto".into()))?;
        let pos = clamp_seek(position_secs, info.duration_secs);
        self.stop_flag = Arc::new(AtomicBool::new(false));
        self.audio.reset(self.state.volume, self.state.muted);
        self.pending_frame = None;

        if info.has_video {
            self.spawn_video(&path, &info, pos)?;
        }
        if info.has_audio {
            // Se l'audio non parte, il video continua col wall clock:
            // degrado dichiarato, mai crash.
            if let Err(e) = self.spawn_audio(&path, pos) {
                eprintln!("player: audio sidecar non avviato: {e}");
            }
        }
        self.start_position_secs = pos;
        self.state.position_secs = pos;
        self.started_at = Some(Instant::now());
        self.state.playing = true;
        Ok(())
    }

    fn spawn_video(&mut self, path: &Path, info: &MediaInfo, pos: f64) -> Result<(), MediaError> {
        let (w, h) = info.frame_dims();
        let fps = info.output_fps();
        let mut child = Command::new(tools::resolve(tools::Tool::Ffmpeg))
            .args(["-v", "error", "-ss", &format!("{pos:.3}"), "-i"])
            .arg(path)
            .args([
                "-an",
                "-vf",
                &format!("fps={fps:.3},scale={w}:{h}"),
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| spawn_error("ffmpeg (video)", e))?;
        let mut stdout = child.stdout.take().expect("stdout piped");
        let (tx, rx): (SyncSender<Frame>, Receiver<Frame>) = sync_channel(FRAME_QUEUE);
        let frame_bytes = w as usize * h as usize * 4;
        let handle = std::thread::spawn(move || {
            let mut index: u64 = 0;
            loop {
                let mut rgba = vec![0u8; frame_bytes];
                if stdout.read_exact(&mut rgba).is_err() {
                    break; // EOF o processo terminato
                }
                let frame = Frame {
                    timestamp_secs: frame_timestamp(pos, index, fps),
                    width: w,
                    height: h,
                    rgba,
                };
                index += 1;
                if tx.send(frame).is_err() {
                    break; // UI chiusa
                }
            }
        });
        self.video_child = Some(child);
        self.frame_rx = Some(rx);
        self.threads.push(handle);
        Ok(())
    }

    fn spawn_audio(&mut self, path: &Path, pos: f64) -> Result<(), MediaError> {
        let mut child = Command::new(tools::resolve(tools::Tool::Ffmpeg))
            .args(["-v", "error", "-ss", &format!("{pos:.3}"), "-i"])
            .arg(path)
            .args([
                "-vn",
                "-af",
                &format!("atempo={:.2}", self.state.speed),
                "-ac",
                "2",
                "-ar",
                &self.sample_rate.to_string(),
                "-f",
                "f32le",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| spawn_error("ffmpeg (audio)", e))?;
        let mut stdout = child.stdout.take().expect("stdout piped");
        let tap = self.audio.clone();
        let stop = Arc::clone(&self.stop_flag);
        let cap_samples = self.sample_rate as usize * 2 * AUDIO_BUFFER_SECS;
        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 32 * 1024];
            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                // Backpressure: ring pieno -> aspetta il consumatore.
                while tap.queued_samples() > cap_samples && !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match stdout.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let samples: Vec<f32> = buf[..n - (n % 4)]
                            .chunks_exact(4)
                            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                            .collect();
                        tap.push(&samples);
                    }
                }
            }
            tap.set_eof();
        });
        self.audio_child = Some(child);
        self.threads.push(handle);
        Ok(())
    }

    /// Termina i sidecar e i thread lettori: kill + wait, niente zombie.
    pub fn stop_sidecars(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        for child in [&mut self.video_child, &mut self.audio_child] {
            if let Some(mut c) = child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        self.frame_rx = None;
        self.pending_frame = None;
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        self.audio.deactivate();
        self.started_at = None;
    }
}

impl Drop for PlayerEngine {
    fn drop(&mut self) {
        self.stop_sidecars();
    }
}

fn spawn_error(what: &str, e: std::io::Error) -> MediaError {
    if e.kind() == std::io::ErrorKind::NotFound {
        MediaError::ToolMissing(what.into())
    } else {
        MediaError::Io(e)
    }
}

/// Formatta secondi come m:ss (o h:mm:ss oltre l'ora) per la UI.
pub fn format_time(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_next_prev_e_fine() {
        let mut pl = Playlist::new(vec![PathBuf::from("a.mp4"), PathBuf::from("b.mp3")], 0);
        assert_eq!(pl.current(), Some(Path::new("a.mp4")));
        assert!(pl.has_next() && !pl.has_prev());
        assert_eq!(pl.next_item(), Some(Path::new("b.mp3")));
        assert_eq!(pl.next_item(), None); // fine playlist: resta sull'ultimo
        assert_eq!(pl.current(), Some(Path::new("b.mp3")));
        assert_eq!(pl.prev_item(), Some(Path::new("a.mp4")));
        assert_eq!(pl.prev_item(), None);
        let vuota = Playlist::new(vec![], 5);
        assert!(vuota.is_empty() && vuota.current().is_none());
        let clamp = Playlist::new(vec![PathBuf::from("x.mp4")], 99);
        assert_eq!(clamp.index(), 0);
    }

    #[test]
    fn seek_clamp_e_stato() {
        assert_eq!(clamp_seek(-3.0, 10.0), 0.0);
        assert_eq!(clamp_seek(99.0, 10.0), 10.0);
        assert_eq!(clamp_seek(5.0, 0.0), 5.0); // durata ignota
        let mut s = PlayerState {
            duration_secs: 60.0,
            ..Default::default()
        };
        s.seek_by(90.0);
        assert_eq!(s.position_secs, 60.0);
        assert!(s.at_end());
        s.seek_by(-5.0);
        assert_eq!(s.position_secs, 55.0);
        assert!(s.set_speed(1.25));
        assert!(!s.set_speed(3.0)); // fuori dalle velocita' dichiarate
        assert_eq!(s.speed, 1.25);
        s.set_volume(2.0);
        assert_eq!(s.volume, 1.0);
        s.muted = true;
        assert_eq!(s.gain(), 0.0);
        s.set_volume(0.5); // alzare il volume toglie il muto
        assert!(!s.muted && s.gain() == 0.5);
    }

    #[test]
    fn frame_timestamp_fps_e_dimensioni() {
        assert_eq!(frame_timestamp(10.0, 0, 30.0), 10.0);
        assert!((frame_timestamp(10.0, 30, 30.0) - 11.0).abs() < 1e-9);
        assert_eq!(frame_timestamp(10.0, 5, 0.0), 10.0);
        assert_eq!(output_fps(Some(60.0)), 30.0);
        assert_eq!(output_fps(Some(24.0)), 24.0);
        assert_eq!(output_fps(None), 30.0);
        assert_eq!(scaled_dims(3840, 2160, 1280), (1280, 720));
        assert_eq!(scaled_dims(640, 360, 1280), (640, 360)); // niente upscale
        assert_eq!(scaled_dims(720, 1280, 1280), (720, 1280));
        assert_eq!(scaled_dims(0, 0, 1280), (2, 2));
        assert!((parse_frame_rate(Some("30000/1001")).unwrap() - 29.97).abs() < 0.01);
        assert_eq!(parse_frame_rate(Some("0/0")), None);
        assert_eq!(parse_frame_rate(None), None);
    }

    #[test]
    fn audio_tap_gain_muto_e_clock() {
        let tap = AudioTap::new();
        tap.reset(0.5, false);
        tap.push(&[1.0, -1.0, 0.5, 0.5]);
        let mut out = [0.0f32; 4];
        tap.fill(&mut out, 2);
        assert_eq!(out, [0.5, -0.5, 0.25, 0.25]);
        assert_eq!(tap.consumed_frames(), 2);
        // Underrun senza EOF: silenzio, clock fermo.
        let mut out2 = [9.0f32; 4];
        tap.fill(&mut out2, 2);
        assert_eq!(out2, [0.0; 4]);
        assert_eq!(tap.consumed_frames(), 2);
        // A EOF il silenzio conta: la posizione raggiunge la fine.
        tap.set_eof();
        tap.fill(&mut out2, 2);
        assert_eq!(tap.consumed_frames(), 4);
        // Muto: campioni consumati ma gain zero.
        tap.reset(1.0, true);
        tap.push(&[1.0, 1.0]);
        let mut out3 = [9.0f32; 2];
        tap.fill(&mut out3, 2);
        assert_eq!(out3, [0.0, 0.0]);
        assert_eq!(tap.consumed_frames(), 1);
        // Mono: mix dei due canali.
        tap.reset(1.0, false);
        tap.push(&[1.0, 0.0]);
        let mut mono = [0.0f32; 1];
        tap.fill(&mut mono, 1);
        assert_eq!(mono, [0.5]);
    }

    #[test]
    fn format_time_m_ss() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.4), "1:05");
        assert_eq!(format_time(3661.0), "1:01:01");
        assert_eq!(format_time(-2.0), "0:00");
    }
}
