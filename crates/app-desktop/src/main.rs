// Niente finestra console su Windows: subsystem GUI. Senza questo attributo
// Windows apre un terminale accanto all'app e chiuderlo uccide l'app
// (bug riportato dall'utente su alpha.1). La CLI resta con console.
#![cfg_attr(windows, windows_subsystem = "windows")]

//! Asset browser desktop (egui/eframe). Zero logica di business: scan,
//! thumbnail e stato strumenti arrivano da core-media.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_media::player::{AudioTap, PlayerEngine, Playlist, SPEEDS, format_time};
use core_media::scan::ScannedAsset;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui;

/// Intervallo tra frame dell'hover-preview animata.
const HOVER_FRAME_INTERVAL_SECS: f64 = 0.6;

/// Indice frame corrente nel ciclo hover (funzione pura, testabile).
fn hover_frame_index(elapsed_secs: f64, frame_count: usize) -> usize {
    if frame_count == 0 {
        return 0;
    }
    let step = (elapsed_secs.max(0.0) / HOVER_FRAME_INTERVAL_SECS) as usize;
    step % frame_count
}

/// Modalita' test visivo deterministica (CI): apre una cartella fixture,
/// cattura screenshot PNG via ViewportCommand::Screenshot (framebuffer
/// reale eframe/glow), forza lo stato hover sul primo video e ricattura,
/// poi chiude con codice 0. Timeout rigido: codice 2, mai appesa in CI.
/// Nessuna logica media: scan/thumbnail restano nel core.
struct VisualTest {
    out_dir: PathBuf,
    stage: VisualStage,
    frames_in_stage: u32,
    started: Instant,
    shared: Arc<Mutex<VisualShared>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisualStage {
    Scan,
    GridShot,
    HoverShot,
    PlayerShot,
    Done,
}

#[derive(Default)]
struct VisualShared {
    grid_done: bool,
    hover_done: bool,
    player_done: bool,
    error: Option<String>,
}

const VISUAL_TIMEOUT_SECS: u64 = 60;
/// Frame di attesa dopo scan/hover prima della cattura: le texture sono
/// caricate in modo sincrono, bastano pochi pass per layout e upload GPU.
const VISUAL_SETTLE_FRAMES: u32 = 10;

/// kind: 0=griglia, 1=hover, 2=player.
fn save_screenshot_png(
    shared: &Arc<Mutex<VisualShared>>,
    path: PathBuf,
    kind: u8,
) -> egui::ScreenshotCallback {
    let shared = Arc::clone(shared);
    egui::ScreenshotCallback::new(move |image| {
        let [w, h] = image.resolution();
        let raw: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
        let result = image::save_buffer(&path, &raw, w as u32, h as u32, image::ColorType::Rgba8)
            .map_err(|e| format!("salvataggio {}: {e}", path.display()));
        let mut guard = shared.lock().expect("mutex visual test");
        match result {
            Ok(()) => match kind {
                1 => guard.hover_done = true,
                2 => guard.player_done = true,
                _ => guard.grid_done = true,
            },
            Err(e) => guard.error = Some(e),
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Library,
    Player,
}

/// Stato UI del player: il motore e la logica stanno in core-media,
/// qui solo texture, slider e navigazione.
struct PlayerUi {
    engine: PlayerEngine,
    playlist: Playlist,
    texture: Option<egui::TextureHandle>,
    seek_value: f32,
    seeking: bool,
    error: String,
}

struct AssetBrowser {
    folder: String,
    assets: Vec<ScannedAsset>,
    textures: Vec<Option<egui::TextureHandle>>,
    /// Frame hover-strip per indice asset, caricati pigramente dal core.
    hover_textures: HashMap<usize, Vec<egui::TextureHandle>>,
    hovered: Option<usize>,
    hover_started_at: f64,
    status: String,
    /// Descrizione leggibile della selezione corrente (cartella/file).
    current_label: String,
    recent_folder: Option<PathBuf>,
    tools_line: String,
    visual_test: Option<VisualTest>,
    pending_initial_scan: bool,
    view: View,
    player: Option<PlayerUi>,
    /// Tap PCM condiviso col callback cpal (produttore: core).
    audio_tap: AudioTap,
    /// Stream cpal tenuto vivo; None = nessun device (CI, muto).
    audio_stream: Option<cpal::Stream>,
    audio_rate: u32,
    audio_device_ok: bool,
    audio_init_done: bool,
    fullscreen: bool,
}

impl Default for AssetBrowser {
    fn default() -> Self {
        let tools = core_media::tools::detect_all(&core_media::tools::ToolConfig::default());
        let tools_line = tools
            .iter()
            .map(|t| {
                format!(
                    "{}: {}",
                    t.tool.name(),
                    if t.available() { "OK" } else { "MANCANTE" }
                )
            })
            .collect::<Vec<_>>()
            .join("  |  ");
        Self {
            folder: String::new(),
            assets: Vec::new(),
            textures: Vec::new(),
            hover_textures: HashMap::new(),
            hovered: None,
            hover_started_at: 0.0,
            status: "Nessun asset caricato".into(),
            current_label: String::new(),
            recent_folder: load_recent_folder(),
            tools_line,
            visual_test: None,
            pending_initial_scan: false,
            view: View::Library,
            player: None,
            audio_tap: AudioTap::new(),
            audio_stream: None,
            audio_rate: 48_000,
            audio_device_ok: false,
            audio_init_done: false,
            fullscreen: false,
        }
    }
}

impl AssetBrowser {
    fn new(fixture: Option<PathBuf>, screenshot_dir: Option<PathBuf>) -> Self {
        let mut app = Self::default();
        if let Some(dir) = screenshot_dir {
            app.folder = fixture
                .as_ref()
                .map(|f| f.display().to_string())
                .unwrap_or_default();
            app.visual_test = Some(VisualTest {
                out_dir: dir,
                stage: VisualStage::Scan,
                frames_in_stage: 0,
                started: Instant::now(),
                shared: Arc::new(Mutex::new(VisualShared::default())),
            });
        } else if let Some(f) = fixture {
            app.folder = f.display().to_string();
            app.pending_initial_scan = true;
        }
        app
    }

    fn scan(&mut self, ctx: &egui::Context) {
        let root = PathBuf::from(self.folder.trim());
        self.add_paths(ctx, &[root], true);
    }

    /// Aggiunge cartelle e/o file sfusi alla griglia (core espande e
    /// deduplica). `replace` svuota la selezione precedente.
    fn add_paths(&mut self, ctx: &egui::Context, paths: &[PathBuf], replace: bool) {
        let (mut assets, ignored) = core_media::scan::assets_from_paths(paths);
        if !replace {
            let mut merged: Vec<PathBuf> = self.assets.iter().map(|a| a.path.clone()).collect();
            merged.extend(paths.iter().cloned());
            let (all, _) = core_media::scan::assets_from_paths(&merged);
            assets = all;
        }
        if assets.is_empty() {
            self.status =
                "Nessun file multimediale trovato nella selezione. Prova con video, foto o audio."
                    .into();
            if replace {
                self.assets.clear();
                self.textures.clear();
                self.hover_textures.clear();
                self.hovered = None;
                self.current_label.clear();
            }
            return;
        }
        self.textures = assets.iter().map(|a| load_thumbnail(ctx, a)).collect();
        self.hover_textures.clear();
        self.hovered = None;
        self.current_label = if paths.len() == 1 {
            paths[0].display().to_string()
        } else {
            format!("{} elementi selezionati", paths.len())
        };
        self.status = if ignored > 0 {
            format!(
                "{} asset caricati ({} elementi ignorati: non supportati o illeggibili)",
                assets.len(),
                ignored
            )
        } else {
            format!("{} asset caricati", assets.len())
        };
        self.assets = assets;
    }

    fn open_folder_dialog(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new().set_title("Apri cartella media");
        if let Some(recent) = &self.recent_folder {
            dialog = dialog.set_directory(recent);
        }
        if let Some(folder) = dialog.pick_folder() {
            self.folder = folder.display().to_string();
            self.recent_folder = Some(folder.clone());
            save_recent_folder(&folder);
            self.add_paths(ctx, &[folder], true);
        }
    }

    fn add_files_dialog(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Aggiungi file media")
            .add_filter(
                "Media",
                &[
                    "mp4", "mkv", "mov", "webm", "avi", "m4v", "mp3", "wav", "flac", "opus", "m4a",
                    "aac", "ogg", "jpg", "jpeg", "png", "webp", "gif", "avif", "tif", "tiff",
                    "srt", "vtt", "ass",
                ],
            )
            .add_filter("Tutti i file", &["*"]);
        if let Some(recent) = &self.recent_folder {
            dialog = dialog.set_directory(recent);
        }
        if let Some(files) = dialog.pick_files() {
            if !files.is_empty() {
                self.add_paths(ctx, &files, false);
            }
        }
    }
}

impl AssetBrowser {
    /// Carica dal core l'hover-strip dell'asset sotto il mouse (una volta,
    /// poi resta in cache texture). Zero logica media nella UI.
    fn ensure_hover_strip(&mut self, ctx: &egui::Context) {
        let Some(i) = self.hovered else { return };
        if self.hover_textures.contains_key(&i) {
            return;
        }
        let Some(asset) = self.assets.get(i) else {
            return;
        };
        if asset.kind != core_project::AssetKind::Video {
            self.hover_textures.insert(i, Vec::new());
            return;
        }
        let cache = std::env::temp_dir().join("ancora-media-suite-cache");
        let frames = core_media::thumb::hover_strip(&asset.path, 320, &cache)
            .map(|strip| {
                strip
                    .iter()
                    .filter_map(|f| load_texture(ctx, f))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.hover_textures.insert(i, frames);
    }
}

impl AssetBrowser {
    /// Inizializza l'output audio nativo una sola volta. Nessun device
    /// (runner CI, VM senza scheda): audio_device_ok=false, il player
    /// usa il wall clock in muto. Mai panic su device assente.
    fn ensure_audio(&mut self) {
        if self.audio_init_done {
            return;
        }
        self.audio_init_done = true;
        let host = cpal::default_host();
        let Some(device) = host.default_output_device() else {
            return;
        };
        // Config f32 preferita a 48 kHz; altrimenti il default del device
        // se e' f32. Il core produce PCM alla frequenza scelta.
        let chosen = device
            .supported_output_configs()
            .ok()
            .and_then(|configs| {
                let mut best: Option<cpal::SupportedStreamConfig> = None;
                for range in configs {
                    if range.sample_format() != cpal::SampleFormat::F32 {
                        continue;
                    }
                    let rate =
                        if range.min_sample_rate() <= 48_000 && 48_000 <= range.max_sample_rate() {
                            48_000
                        } else {
                            range.max_sample_rate()
                        };
                    let cfg = range.with_sample_rate(rate);
                    if best.is_none() || cfg.channels() == 2 {
                        best = Some(cfg);
                    }
                    if cfg.channels() == 2 && rate == 48_000 {
                        break;
                    }
                }
                best
            })
            .or_else(|| {
                device
                    .default_output_config()
                    .ok()
                    .filter(|c| c.sample_format() == cpal::SampleFormat::F32)
            });
        let Some(config) = chosen else {
            return;
        };
        let channels = config.channels() as usize;
        let rate = config.sample_rate();
        let tap = self.audio_tap.clone();
        let stream = device.build_output_stream(
            config.into(),
            move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
                tap.fill(data, channels);
            },
            |err| eprintln!("player: errore device audio: {err}"),
            None,
        );
        match stream {
            Ok(stream) => {
                if stream.play().is_ok() {
                    self.audio_rate = rate;
                    self.audio_device_ok = true;
                    self.audio_stream = Some(stream);
                }
            }
            Err(e) => eprintln!("player: stream audio non creato: {e}"),
        }
    }

    /// Apre il player sull'asset indicato: playlist = video/audio
    /// correnti in griglia. `start_secs` > 0 con autoplay=false mostra
    /// il frame fermo a quel timestamp (seek da fermo, test visivo).
    fn open_player(
        &mut self,
        ctx: &egui::Context,
        asset_index: usize,
        autoplay: bool,
        start_secs: f64,
    ) {
        if self.visual_test.is_none() {
            self.ensure_audio();
        }
        let playable: Vec<(usize, PathBuf)> = self
            .assets
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                matches!(
                    a.kind,
                    core_project::AssetKind::Video | core_project::AssetKind::Audio
                )
            })
            .map(|(i, a)| (i, a.path.clone()))
            .collect();
        let Some(start) = playable.iter().position(|(i, _)| *i == asset_index) else {
            return;
        };
        let playlist = Playlist::new(playable.into_iter().map(|(_, p)| p).collect(), start);
        // Conserva volume/velocita'/muto del player precedente.
        let (volume, speed, muted) = self
            .player
            .as_ref()
            .map(|p| {
                (
                    p.engine.state.volume,
                    p.engine.state.speed,
                    p.engine.state.muted,
                )
            })
            .unwrap_or((0.8, 1.0, false));
        if let Some(old) = &mut self.player {
            old.engine.pause();
        }
        let mut player = PlayerUi {
            engine: PlayerEngine::new(
                self.audio_tap.clone(),
                self.audio_rate,
                self.audio_device_ok,
            ),
            playlist,
            texture: None,
            seek_value: start_secs as f32,
            seeking: false,
            error: String::new(),
        };
        player.engine.state.volume = volume;
        player.engine.state.muted = muted;
        let _ = player.engine.state.set_speed(speed);
        self.player = Some(player);
        self.load_current(ctx, autoplay, start_secs);
        self.view = View::Player;
    }

    /// Carica il brano corrente della playlist nel motore.
    fn load_current(&mut self, ctx: &egui::Context, autoplay: bool, start_secs: f64) {
        let Some(player) = &mut self.player else {
            return;
        };
        let Some(path) = player.playlist.current().map(Path::to_path_buf) else {
            return;
        };
        player.texture = None;
        player.error.clear();
        match player.engine.open(&path) {
            Ok(_) => {
                if start_secs > 0.0 {
                    let _ = player.engine.seek_to(start_secs);
                }
                if autoplay {
                    if let Err(e) = player.engine.play() {
                        player.error = format!("Riproduzione non avviata: {e}");
                    }
                } else {
                    Self::show_still(ctx, player);
                }
            }
            Err(e) => player.error = format!("Apertura fallita: {e}"),
        }
    }

    /// Frame fermo alla posizione corrente (pausa/seek da fermo).
    fn show_still(ctx: &egui::Context, player: &mut PlayerUi) {
        let pos = player.engine.position();
        if let Some(frame) = player.engine.still_frame(pos) {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [frame.width as usize, frame.height as usize],
                &frame.rgba,
            );
            match &mut player.texture {
                Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                None => {
                    player.texture =
                        Some(ctx.load_texture("player-frame", image, egui::TextureOptions::LINEAR))
                }
            }
        }
    }

    /// Avanza/retrocede in playlist e carica il brano.
    fn playlist_step(&mut self, ctx: &egui::Context, forward: bool, autoplay: bool) {
        let moved = match &mut self.player {
            Some(player) => {
                if forward {
                    player.playlist.next_item().is_some()
                } else {
                    player.playlist.prev_item().is_some()
                }
            }
            None => false,
        };
        if moved {
            self.load_current(ctx, autoplay, 0.0);
        }
    }

    /// Ogni frame in vista player: frame dovuto -> texture, fine brano
    /// -> successivo in playlist, repaint a cadenza video.
    fn drive_player(&mut self, ctx: &egui::Context) {
        if self.view != View::Player {
            return;
        }
        let ended = self.player.as_ref().is_some_and(|p| p.engine.ended());
        if ended {
            let has_next = self.player.as_ref().is_some_and(|p| p.playlist.has_next());
            if has_next {
                self.playlist_step(ctx, true, true);
            } else if let Some(player) = &mut self.player {
                player.engine.pause();
                player.engine.state.position_secs = player.engine.state.duration_secs;
            }
            return;
        }
        if let Some(player) = &mut self.player {
            if player.engine.state.playing {
                ctx.request_repaint_after(Duration::from_millis(16));
                if let Some(frame) = player.engine.poll_frame() {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [frame.width as usize, frame.height as usize],
                        &frame.rgba,
                    );
                    match &mut player.texture {
                        Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                        None => {
                            player.texture = Some(ctx.load_texture(
                                "player-frame",
                                image,
                                egui::TextureOptions::LINEAR,
                            ))
                        }
                    }
                }
            }
        }
    }

    fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        self.fullscreen = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    /// Scorciatoie player: spazio, frecce +-5 s, M muto, F fullscreen,
    /// Esc esce da fullscreen o torna alla libreria.
    fn player_keys(&mut self, ctx: &egui::Context) {
        if self.view != View::Player || self.visual_test.is_some() {
            return;
        }
        let (space, left, right, m, f, esc) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::M),
                i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if esc {
            if self.fullscreen {
                self.set_fullscreen(ctx, false);
            } else {
                self.view = View::Library;
            }
            return;
        }
        if f {
            let on = !self.fullscreen;
            self.set_fullscreen(ctx, on);
        }
        if let Some(player) = &mut self.player {
            if space {
                if let Err(e) = player.engine.toggle() {
                    player.error = format!("{e}");
                } else if !player.engine.state.playing {
                    Self::show_still(ctx, player);
                }
            }
            if left {
                let _ = player.engine.seek_by(-5.0);
                if !player.engine.state.playing {
                    Self::show_still(ctx, player);
                }
            }
            if right {
                let _ = player.engine.seek_by(5.0);
                if !player.engine.state.playing {
                    Self::show_still(ctx, player);
                }
            }
            if m {
                player.engine.toggle_muted();
            }
        }
    }
}

impl AssetBrowser {
    /// Vista player: video a tutto spazio disponibile, controlli sotto.
    /// Solo presentazione: stato e processi stanno nel core.
    fn show_player(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(player) = &mut self.player else {
            ui.heading("Nessun media in riproduzione");
            ui.label("Torna alla Libreria e premi Riproduci su un video o un audio.");
            return;
        };
        let title = player
            .playlist
            .current()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        ui.horizontal(|ui| {
            ui.heading(&title);
            ui.label(format!(
                "({} di {})",
                player.playlist.index() + 1,
                player.playlist.len()
            ));
        });
        if !player.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &player.error);
        }
        // Area video: spazio residuo meno i controlli (~150 px).
        let avail = ui.available_size();
        let video_h = (avail.y - 150.0).max(120.0);
        let is_video = player.engine.info().is_some_and(|i| i.has_video);
        ui.allocate_ui_with_layout(
            egui::vec2(avail.x, video_h),
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
            |ui| {
                if is_video {
                    if let Some(tex) = &player.texture {
                        let [tw, th] = tex.resolution();
                        let scale = (avail.x / tw as f32).min(video_h / th as f32);
                        let size = egui::vec2(tw as f32 * scale, th as f32 * scale);
                        ui.add(egui::Image::new((tex.id(), size)));
                    } else {
                        ui.label("Caricamento frame...");
                    }
                } else {
                    ui.heading("Audio");
                    ui.label(&title);
                }
            },
        );

        let duration = player.engine.state.duration_secs;
        let position = player.engine.position();
        if !player.seeking {
            player.seek_value = position as f32;
        }
        let row_w = ui.available_width();
        ui.horizontal(|ui| {
            ui.label(format_time(position));
            let slider_w = (row_w - 90.0).max(120.0);
            let resp = ui.add_sized(
                [slider_w, 20.0],
                egui::Slider::new(&mut player.seek_value, 0.0..=(duration as f32).max(0.1))
                    .show_value(false),
            );
            if resp.drag_started() {
                player.seeking = true;
            }
            if resp.drag_stopped() || resp.clicked() {
                player.seeking = false;
                let target = player.seek_value as f64;
                let _ = player.engine.seek_to(target);
                if !player.engine.state.playing {
                    Self::show_still(ctx, player);
                }
            }
            ui.label(format_time(duration));
        });

        let mut step: Option<bool> = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    player.playlist.has_prev(),
                    egui::Button::new("|< Precedente"),
                )
                .clicked()
            {
                step = Some(false);
            }
            let label = if player.engine.state.playing {
                "Pausa"
            } else {
                "Riproduci"
            };
            if ui
                .add(egui::Button::new(label).min_size(egui::vec2(110.0, 32.0)))
                .clicked()
            {
                if let Err(e) = player.engine.toggle() {
                    player.error = format!("{e}");
                } else if !player.engine.state.playing {
                    Self::show_still(ctx, player);
                }
            }
            if ui
                .add_enabled(
                    player.playlist.has_next(),
                    egui::Button::new("Successivo >|"),
                )
                .clicked()
            {
                step = Some(true);
            }
            ui.separator();
            ui.label("Volume");
            let mut volume = player.engine.state.volume;
            if ui
                .add_sized(
                    [100.0, 20.0],
                    egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false),
                )
                .changed()
            {
                player.engine.set_volume(volume);
            }
            let mute_label = if player.engine.state.muted {
                "Riattiva audio"
            } else {
                "Muto"
            };
            if ui.button(mute_label).clicked() {
                player.engine.toggle_muted();
            }
            ui.separator();
            ui.label("Velocita'");
            for speed in SPEEDS {
                let selected = (player.engine.state.speed - speed).abs() < f64::EPSILON;
                if ui.selectable_label(selected, format!("{speed}x")).clicked() {
                    let _ = player.engine.set_speed(speed);
                }
            }
            ui.separator();
            let fs_label = if self.fullscreen {
                "Esci da schermo intero"
            } else {
                "Schermo intero"
            };
            if ui.button(fs_label).clicked() {
                let on = !self.fullscreen;
                self.fullscreen = on;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
            }
        });
        // Riga di stato onesta: clock, fps, risoluzione frame.
        let info_line = match player.engine.info() {
            Some(info) => {
                let (w, h) = info.frame_dims();
                let clock = if player.engine.audio_clock() {
                    "audio nativo, clock campioni"
                } else if info.has_audio {
                    "nessun device audio: muto, clock di sistema"
                } else {
                    "nessuna traccia audio, clock di sistema"
                };
                if info.has_video {
                    format!(
                        "Frame {w}x{h} a {:.0} fps max (pipe FFmpeg) | {clock}",
                        info.output_fps()
                    )
                } else {
                    clock.to_string()
                }
            }
            None => String::new(),
        };
        ui.small(info_line);
        ui.small(
            "Spazio: play/pausa | Frecce: +-5 s | M: muto | F: schermo intero | Esc: indietro",
        );
        if let Some(forward) = step {
            let autoplay = self.player.as_ref().is_some_and(|p| p.engine.state.playing);
            self.playlist_step(ctx, forward, autoplay);
        }
    }
}

impl AssetBrowser {
    /// Macchina a stati del test visivo, chiamata a ogni frame.
    fn drive_visual_test(&mut self, ctx: &egui::Context) {
        let Some(test) = &self.visual_test else {
            return;
        };
        if test.started.elapsed().as_secs() > VISUAL_TIMEOUT_SECS {
            eprintln!("visual-test: timeout dopo {VISUAL_TIMEOUT_SECS}s");
            std::process::exit(2);
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        let shared = Arc::clone(&test.shared);
        let out_dir = test.out_dir.clone();
        let (grid_done, hover_done, player_done, error) = {
            let g = shared.lock().expect("mutex visual test");
            (g.grid_done, g.hover_done, g.player_done, g.error.clone())
        };
        if let Some(e) = error {
            eprintln!("visual-test: {e}");
            std::process::exit(2);
        }
        let test = self.visual_test.as_mut().expect("visual test presente");
        test.frames_in_stage += 1;
        let stage = test.stage;
        let frames = test.frames_in_stage;
        match stage {
            VisualStage::Scan => {
                self.scan(ctx);
                if self.assets.is_empty() {
                    eprintln!("visual-test: fixture senza asset: {}", self.status);
                    std::process::exit(2);
                }
                let test = self.visual_test.as_mut().expect("visual test presente");
                test.stage = VisualStage::GridShot;
                test.frames_in_stage = 0;
            }
            VisualStage::GridShot => {
                if grid_done {
                    // Hover forzato sul primo video, frame strip avanzato
                    // (1,9s simulati = quarto frame, 75%) per distinguerlo dalla
                    // thumbnail statica al 50%.
                    let now = ctx.input(|i| i.time);
                    self.hovered = self
                        .assets
                        .iter()
                        .position(|a| a.kind == core_project::AssetKind::Video);
                    self.hover_started_at = now - 1.9;
                    let test = self.visual_test.as_mut().expect("visual test presente");
                    test.stage = VisualStage::HoverShot;
                    test.frames_in_stage = 0;
                } else if frames == VISUAL_SETTLE_FRAMES {
                    let path = out_dir.join("01-grid.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(save_screenshot_png(
                        &shared, path, 0,
                    )));
                }
            }
            VisualStage::HoverShot => {
                if hover_done {
                    // Player deterministico: primo video in pausa a 3,5 s
                    // (segmento giallo della fixture), frame reale dal
                    // sidecar, nessun device audio coinvolto.
                    let first_video = self
                        .assets
                        .iter()
                        .position(|a| a.kind == core_project::AssetKind::Video);
                    match first_video {
                        Some(i) => self.open_player(ctx, i, false, 3.5),
                        None => {
                            eprintln!("visual-test: nessun video per il player");
                            std::process::exit(2);
                        }
                    }
                    let test = self.visual_test.as_mut().expect("visual test presente");
                    test.stage = VisualStage::PlayerShot;
                    test.frames_in_stage = 0;
                } else if frames == VISUAL_SETTLE_FRAMES {
                    let path = out_dir.join("02-hover.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(save_screenshot_png(
                        &shared, path, 1,
                    )));
                }
            }
            VisualStage::PlayerShot => {
                if player_done {
                    let test = self.visual_test.as_mut().expect("visual test presente");
                    test.stage = VisualStage::Done;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else if frames == VISUAL_SETTLE_FRAMES {
                    let path = out_dir.join("03-player.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(save_screenshot_png(
                        &shared, path, 2,
                    )));
                }
            }
            VisualStage::Done => {}
        }
    }
}

fn recent_folder_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("ancora-media-suite").join("recent-folder.txt"))
}

fn load_recent_folder() -> Option<PathBuf> {
    let text = std::fs::read_to_string(recent_folder_file()?).ok()?;
    let path = PathBuf::from(text.trim());
    path.is_dir().then_some(path)
}

fn save_recent_folder(folder: &Path) {
    if let Some(file) = recent_folder_file() {
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(file, folder.display().to_string());
    }
}

/// Doppio click: apre con l'app predefinita del sistema. Argomenti passati
/// come argv separati, mai interpolati in una shell.
fn open_with_default_app(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

fn load_texture(ctx: &egui::Context, path: &std::path::Path) -> Option<egui::TextureHandle> {
    let img = image::open(path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(
        path.display().to_string(),
        color,
        egui::TextureOptions::LINEAR,
    ))
}

/// Thumbnail dal core (cache su disco) decodificata in texture egui.
/// Solo video per ora; gli altri tipi mostrano una scheda testuale.
fn load_thumbnail(ctx: &egui::Context, asset: &ScannedAsset) -> Option<egui::TextureHandle> {
    if asset.kind == core_project::AssetKind::Image {
        // Foto sfuse o da cartella: decodifica diretta (jpeg/png).
        return load_texture(ctx, &asset.path);
    }
    if asset.kind != core_project::AssetKind::Video {
        return None;
    }
    let cache = std::env::temp_dir().join("ancora-media-suite-cache");
    let thumb = core_media::thumb::thumbnail(&asset.path, 0.5, 320, &cache).ok()?;
    load_texture(ctx, &thumb)
}

impl eframe::App for AssetBrowser {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.pending_initial_scan {
            self.pending_initial_scan = false;
            self.scan(&ctx);
        }
        self.drive_visual_test(&ctx);
        self.drive_player(&ctx);
        self.player_keys(&ctx);
        self.ensure_hover_strip(&ctx);
        let now = ctx.input(|i| i.time);
        if self.hovered.is_some() {
            // Animazione hover: repaint a cadenza frame, non a vuoto.
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        // Drag and drop: file sfusi e cartelle trascinati nella finestra.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        let dragging = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if !dropped.is_empty() && self.visual_test.is_none() {
            self.add_paths(&ctx, &dropped, false);
        }
        egui::Panel::top("bar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Ancora Media Suite");
                if ui
                    .selectable_label(self.view == View::Library, "Libreria")
                    .clicked()
                {
                    self.view = View::Library;
                }
                if ui
                    .add_enabled(
                        self.player.is_some(),
                        egui::Button::selectable(self.view == View::Player, "Player"),
                    )
                    .clicked()
                {
                    self.view = View::Player;
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Apri cartella...").min_size(egui::vec2(130.0, 32.0)))
                    .clicked()
                {
                    self.open_folder_dialog(&ctx);
                }
                if ui
                    .add(egui::Button::new("Aggiungi file...").min_size(egui::vec2(130.0, 32.0)))
                    .clicked()
                {
                    self.add_files_dialog(&ctx);
                }
                if let Some(recent) = self.recent_folder.clone() {
                    if ui.button("Riapri ultima cartella").clicked() {
                        self.folder = recent.display().to_string();
                        self.add_paths(&ctx, &[recent], true);
                    }
                }
                if !self.assets.is_empty() && ui.button("Svuota").clicked() {
                    self.assets.clear();
                    self.textures.clear();
                    self.hover_textures.clear();
                    self.hovered = None;
                    self.current_label.clear();
                    self.status = "Nessun asset caricato".into();
                }
            });
            if !self.current_label.is_empty() {
                ui.label(format!("Selezione: {}", self.current_label));
            }
            ui.label(&self.status);
            ui.small(&self.tools_line);
            ui.small("Trascina qui file o cartelle, oppure usa i pulsanti. Doppio click su video/audio: player integrato; su foto: app predefinita.");
        });
        let mut play_request: Option<usize> = None;
        egui::CentralPanel::default().show(ui, |ui| {
            if self.view == View::Player {
                self.show_player(ui, &ctx);
                return;
            }
            if dragging {
                ui.heading("Rilascia per aggiungere file o cartelle");
            }
            if self.assets.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.heading("Nessun media caricato");
                    ui.label("Premi Apri cartella per scegliere da Esplora file,");
                    ui.label("Aggiungi file per video o foto sfusi,");
                    ui.label("oppure trascina file e cartelle in questa finestra.");
                });
                return;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                let cols = ((ui.available_width() / 180.0) as usize).max(1);
                egui::Grid::new("assets")
                    .num_columns(cols)
                    .spacing([12.0, 12.0])
                    .show(ui, |ui| {
                        let mut hovered_now: Option<usize> = None;
                        for (i, asset) in self.assets.iter().enumerate() {
                            ui.vertical(|ui| {
                                ui.set_width(168.0);
                                // Hover-preview: ciclo dei frame hover-strip
                                // del core finche' il mouse resta sulla scheda.
                                let hover_tex = if self.hovered == Some(i) {
                                    self.hover_textures.get(&i).and_then(|frames| {
                                        // In test visivo tempo congelato: frame
                                        // deterministico indipendente dai tempi CI.
                                        let elapsed = if self.visual_test.is_some() {
                                            1.9
                                        } else {
                                            now - self.hover_started_at
                                        };
                                        frames.get(hover_frame_index(elapsed, frames.len()))
                                    })
                                } else {
                                    None
                                };
                                let tex = hover_tex
                                    .or_else(|| self.textures.get(i).and_then(|t| t.as_ref()));
                                let response = match tex {
                                    Some(tex) => ui.add(
                                        egui::Image::new((tex.id(), egui::vec2(168.0, 95.0)))
                                            .sense(egui::Sense::click()),
                                    ),
                                    None => {
                                        let (rect, resp) = ui.allocate_exact_size(
                                            egui::vec2(168.0, 95.0),
                                            egui::Sense::click(),
                                        );
                                        ui.painter().rect_filled(
                                            rect,
                                            6.0,
                                            ui.visuals().faint_bg_color,
                                        );
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            format!("{:?}", asset.kind),
                                            egui::FontId::proportional(16.0),
                                            ui.visuals().text_color(),
                                        );
                                        resp
                                    }
                                };
                                if response.double_clicked() {
                                    if matches!(
                                        asset.kind,
                                        core_project::AssetKind::Video
                                            | core_project::AssetKind::Audio
                                    ) {
                                        play_request = Some(i);
                                    } else {
                                        open_with_default_app(&asset.path);
                                    }
                                }
                                if response.hovered() {
                                    hovered_now = Some(i);
                                }
                                let name = asset
                                    .path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                ui.label(name);
                                ui.small(format!(
                                    "{:?} - {:.1} MB",
                                    asset.kind,
                                    asset.size_bytes as f64 / 1_000_000.0
                                ));
                                if matches!(
                                    asset.kind,
                                    core_project::AssetKind::Video | core_project::AssetKind::Audio
                                ) && ui.button("Riproduci").clicked()
                                {
                                    play_request = Some(i);
                                }
                            });
                            if (i + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                        // In modalita' test visivo l'hover e' forzato:
                        // il mouse (assente in CI) non deve azzerarlo.
                        if self.visual_test.is_none() && hovered_now != self.hovered {
                            self.hovered = hovered_now;
                            self.hover_started_at = now;
                        }
                    });
            });
        });
        if let Some(i) = play_request {
            self.open_player(&ctx, i, true, 0.0);
        }
    }
}

/// Argomenti supportati:
/// `--folder <dir>` apre la cartella all'avvio (scan automatica in test).
/// `--screenshot-dir <dir>` modalita' test visivo: cattura 01-grid.png e
/// 02-hover.png in <dir>, poi esce con codice 0 (2 su errore/timeout).
fn parse_args() -> (Option<PathBuf>, Option<PathBuf>) {
    let mut folder = None;
    let mut screenshot_dir = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--folder" => folder = args.next().map(PathBuf::from),
            "--screenshot-dir" => screenshot_dir = args.next().map(PathBuf::from),
            other => eprintln!("argomento sconosciuto ignorato: {other}"),
        }
    }
    (folder, screenshot_dir)
}

fn main() -> eframe::Result<()> {
    let (folder, screenshot_dir) = parse_args();
    if let Some(dir) = &screenshot_dir {
        std::fs::create_dir_all(dir).expect("creazione cartella screenshot");
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size([560.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Ancora Media Suite",
        options,
        Box::new(move |_cc| Ok(Box::new(AssetBrowser::new(folder, screenshot_dir)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_frame_cicla_sulla_strip() {
        assert_eq!(hover_frame_index(0.0, 5), 0);
        assert_eq!(hover_frame_index(0.59, 5), 0);
        assert_eq!(hover_frame_index(0.6, 5), 1);
        assert_eq!(hover_frame_index(2.4, 5), 4);
        assert_eq!(hover_frame_index(3.0, 5), 0); // ciclo completo
        assert_eq!(hover_frame_index(10.0, 0), 0); // nessuna frame: sicuro
        assert_eq!(hover_frame_index(-1.0, 5), 0);
    }
}
