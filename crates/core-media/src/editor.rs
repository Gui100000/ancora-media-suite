//! Editor essenziale (Stadio 2): modello timeline puro e testabile,
//! progetto JSON versionato, costruzione argomenti FFmpeg di export come
//! funzione pura, export reale via sidecar FFmpeg (mai librerie GPL
//! linkate). L'UI disegna controlli e anteprima frame-based: zero logica
//! media nella UI. Limiti dichiarati in docs/editor.md.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::player::Frame;
use crate::{MediaError, probe, tools};

pub const EDITOR_SCHEMA_VERSION: u32 = 1;
/// Durata minima di una clip dopo trim/split (sotto, export instabile).
pub const MIN_CLIP_SECS: f64 = 0.1;
/// Fps costanti dell'export social.
pub const EXPORT_FPS: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextPosition {
    Top,
    Center,
    Bottom,
}

impl TextPosition {
    pub fn label(self) -> &'static str {
        match self {
            TextPosition::Top => "Alto",
            TextPosition::Center => "Centro",
            TextPosition::Bottom => "Basso",
        }
    }
    pub fn all() -> [TextPosition; 3] {
        [
            TextPosition::Top,
            TextPosition::Center,
            TextPosition::Bottom,
        ]
    }
}

/// Testo/titolo base: contenuto, posizione, dimensione (px riferiti a
/// un frame 1080p, scalata in export/anteprima) e colore RRGGBB.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextOverlay {
    pub text: String,
    pub position: TextPosition,
    pub size_px: u32,
    pub color_hex: String,
}

impl Default for TextOverlay {
    fn default() -> Self {
        Self {
            text: String::new(),
            position: TextPosition::Bottom,
            size_px: 64,
            color_hex: "FFFFFF".into(),
        }
    }
}

impl TextOverlay {
    pub fn is_active(&self) -> bool {
        !self.text.trim().is_empty()
    }
    fn validate(&self) -> Result<(), MediaError> {
        if self.text.chars().count() > 200 {
            return Err(editor_err("testo troppo lungo (max 200 caratteri)"));
        }
        if !(12..=200).contains(&self.size_px) {
            return Err(editor_err("dimensione testo fuori range 12..=200"));
        }
        let c = self.color_hex.trim().trim_start_matches('#');
        if c.len() != 6 || !c.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(editor_err("colore testo non valido (atteso RRGGBB)"));
        }
        Ok(())
    }
    fn color_normalized(&self) -> String {
        self.color_hex
            .trim()
            .trim_start_matches('#')
            .to_ascii_uppercase()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineClip {
    pub id: u64,
    pub source: String,
    pub source_duration_secs: f64,
    pub has_audio: bool,
    pub trim_start_secs: f64,
    pub trim_end_secs: f64,
    /// 0.0..=2.0 (1.0 = originale).
    pub volume: f32,
    pub muted: bool,
    pub text: Option<TextOverlay>,
}

impl TimelineClip {
    pub fn duration_secs(&self) -> f64 {
        (self.trim_end_secs - self.trim_start_secs).max(0.0)
    }
    pub fn effective_volume(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }
    pub fn file_name(&self) -> String {
        Path::new(&self.source)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.source.clone())
    }
}

/// Traccia audio separata opzionale: parte a 0, in export viene tagliata
/// o riempita di silenzio fino alla durata totale e mixata con amix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioTrack {
    pub source: String,
    pub source_duration_secs: f64,
    pub volume: f32,
    pub muted: bool,
}

impl AudioTrack {
    pub fn effective_volume(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }
    pub fn file_name(&self) -> String {
        Path::new(&self.source)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.source.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorProject {
    pub schema_version: u32,
    pub name: String,
    pub clips: Vec<TimelineClip>,
    pub audio: Option<AudioTrack>,
    pub global_text: Option<TextOverlay>,
    pub next_id: u64,
}

impl Default for EditorProject {
    fn default() -> Self {
        Self::new("Progetto editor")
    }
}

fn editor_err(msg: impl Into<String>) -> MediaError {
    MediaError::Editor(msg.into())
}

impl EditorProject {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema_version: EDITOR_SCHEMA_VERSION,
            name: name.into(),
            clips: Vec::new(),
            audio: None,
            global_text: None,
            next_id: 1,
        }
    }

    pub fn total_duration_secs(&self) -> f64 {
        self.clips.iter().map(|c| c.duration_secs()).sum()
    }

    /// Aggiunge una clip video in coda (trim = intero file). Ritorna id.
    pub fn add_clip(
        &mut self,
        source: &Path,
        source_duration_secs: f64,
        has_audio: bool,
    ) -> Result<u64, MediaError> {
        if source_duration_secs < MIN_CLIP_SECS {
            return Err(editor_err(format!(
                "durata sorgente troppo breve o ignota ({source_duration_secs:.2} s)"
            )));
        }
        let id = self.next_id;
        self.next_id += 1;
        self.clips.push(TimelineClip {
            id,
            source: source.display().to_string(),
            source_duration_secs,
            has_audio,
            trim_start_secs: 0.0,
            trim_end_secs: source_duration_secs,
            volume: 1.0,
            muted: false,
            text: None,
        });
        Ok(id)
    }

    pub fn set_audio_track(
        &mut self,
        source: &Path,
        source_duration_secs: f64,
    ) -> Result<(), MediaError> {
        if source_duration_secs <= 0.0 {
            return Err(editor_err("durata traccia audio ignota"));
        }
        self.audio = Some(AudioTrack {
            source: source.display().to_string(),
            source_duration_secs,
            volume: 1.0,
            muted: false,
        });
        Ok(())
    }

    pub fn remove_clip(&mut self, index: usize) -> Result<TimelineClip, MediaError> {
        if index >= self.clips.len() {
            return Err(editor_err("clip da rimuovere inesistente"));
        }
        Ok(self.clips.remove(index))
    }

    pub fn duplicate_clip(&mut self, index: usize) -> Result<u64, MediaError> {
        let mut copy = self
            .clips
            .get(index)
            .cloned()
            .ok_or_else(|| editor_err("clip da duplicare inesistente"))?;
        copy.id = self.next_id;
        self.next_id += 1;
        let id = copy.id;
        self.clips.insert(index + 1, copy);
        Ok(id)
    }

    /// Riordino su/giu': scambia con il vicino. `false` ai bordi.
    pub fn move_clip(&mut self, index: usize, delta: isize) -> bool {
        let target = index as isize + delta;
        if index >= self.clips.len() || target < 0 || target as usize >= self.clips.len() {
            return false;
        }
        self.clips.swap(index, target as usize);
        true
    }

    /// Trim validato: 0 <= inizio < fine <= durata sorgente, almeno
    /// [`MIN_CLIP_SECS`] residui. Valori fuori range: errore, niente
    /// clamp silenzioso (l'UI mostra il messaggio).
    pub fn set_trim(
        &mut self,
        index: usize,
        start_secs: f64,
        end_secs: f64,
    ) -> Result<(), MediaError> {
        let clip = self
            .clips
            .get_mut(index)
            .ok_or_else(|| editor_err("clip da ritagliare inesistente"))?;
        if !start_secs.is_finite() || !end_secs.is_finite() {
            return Err(editor_err("trim non numerico"));
        }
        if start_secs < 0.0 || end_secs > clip.source_duration_secs + 0.001 {
            return Err(editor_err(format!(
                "trim fuori dalla sorgente (0..{:.2} s)",
                clip.source_duration_secs
            )));
        }
        if end_secs - start_secs < MIN_CLIP_SECS {
            return Err(editor_err(format!(
                "clip troppo corta dopo il trim (minimo {MIN_CLIP_SECS} s)"
            )));
        }
        clip.trim_start_secs = start_secs;
        clip.trim_end_secs = end_secs.min(clip.source_duration_secs);
        Ok(())
    }

    /// Istante di inizio della clip sulla timeline.
    pub fn clip_timeline_start(&self, index: usize) -> f64 {
        self.clips[..index.min(self.clips.len())]
            .iter()
            .map(|c| c.duration_secs())
            .sum()
    }

    /// Mappa un istante timeline in (indice clip, istante sorgente).
    pub fn clip_at_timeline(&self, timeline_secs: f64) -> Option<(usize, f64)> {
        let mut acc = 0.0;
        for (i, clip) in self.clips.iter().enumerate() {
            let dur = clip.duration_secs();
            if timeline_secs < acc + dur || i + 1 == self.clips.len() {
                let offset = (timeline_secs - acc).clamp(0.0, dur);
                return Some((i, clip.trim_start_secs + offset));
            }
            acc += dur;
        }
        None
    }

    /// Divide la clip all'istante sorgente indicato: la seconda meta'
    /// diventa una clip nuova subito dopo. Ritorna il suo indice.
    pub fn split_clip(&mut self, index: usize, source_secs: f64) -> Result<usize, MediaError> {
        let clip = self
            .clips
            .get(index)
            .ok_or_else(|| editor_err("clip da dividere inesistente"))?;
        if source_secs - clip.trim_start_secs < MIN_CLIP_SECS
            || clip.trim_end_secs - source_secs < MIN_CLIP_SECS
        {
            return Err(editor_err(
                "punto di divisione troppo vicino a un bordo della clip",
            ));
        }
        let mut second = clip.clone();
        second.id = self.next_id;
        self.next_id += 1;
        second.trim_start_secs = source_secs;
        self.clips[index].trim_end_secs = source_secs;
        self.clips.insert(index + 1, second);
        Ok(index + 1)
    }

    /// Split al playhead (istante sulla timeline).
    pub fn split_at_timeline(&mut self, timeline_secs: f64) -> Result<usize, MediaError> {
        let (index, source_secs) = self
            .clip_at_timeline(timeline_secs)
            .ok_or_else(|| editor_err("timeline vuota: niente da dividere"))?;
        self.split_clip(index, source_secs)
    }

    /// Testo effettivo per l'anteprima di una clip: quello della clip
    /// se attivo, altrimenti quello globale. In export i due livelli
    /// vengono disegnati entrambi (clip prima del concat, globale dopo).
    pub fn effective_text(&self, index: usize) -> Option<&TextOverlay> {
        self.clips
            .get(index)
            .and_then(|c| c.text.as_ref())
            .filter(|t| t.is_active())
            .or_else(|| self.global_text.as_ref().filter(|t| t.is_active()))
    }

    fn any_active_text(&self) -> bool {
        self.global_text.as_ref().is_some_and(|t| t.is_active())
            || self
                .clips
                .iter()
                .any(|c| c.text.as_ref().is_some_and(|t| t.is_active()))
    }

    pub fn validate(&self) -> Result<(), MediaError> {
        if self.schema_version != EDITOR_SCHEMA_VERSION {
            return Err(editor_err(format!(
                "schema_version {} non supportata (attesa {EDITOR_SCHEMA_VERSION})",
                self.schema_version
            )));
        }
        let mut ids = std::collections::HashSet::new();
        for clip in &self.clips {
            if clip.source.trim().is_empty() || !ids.insert(clip.id) {
                return Err(editor_err("clip con sorgente vuota o id duplicato"));
            }
            if clip.trim_start_secs < 0.0
                || clip.trim_end_secs > clip.source_duration_secs + 0.001
                || clip.duration_secs() < MIN_CLIP_SECS
            {
                return Err(editor_err(format!(
                    "trim non valido per {}",
                    clip.file_name()
                )));
            }
            if !(0.0..=2.0).contains(&clip.volume) {
                return Err(editor_err("volume clip fuori range 0..=2"));
            }
            if let Some(text) = &clip.text {
                text.validate()?;
            }
        }
        if let Some(audio) = &self.audio {
            if audio.source.trim().is_empty() || audio.source_duration_secs <= 0.0 {
                return Err(editor_err("traccia audio non valida"));
            }
            if !(0.0..=2.0).contains(&audio.volume) {
                return Err(editor_err("volume audio fuori range 0..=2"));
            }
        }
        if let Some(text) = &self.global_text {
            text.validate()?;
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, MediaError> {
        self.validate()?;
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(text: &str) -> Result<Self, MediaError> {
        let project: Self = serde_json::from_str(text)?;
        project.validate()?;
        Ok(project)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), MediaError> {
        std::fs::write(path, self.to_json()?)?;
        Ok(())
    }

    pub fn load_from(path: &Path) -> Result<Self, MediaError> {
        Self::from_json(&std::fs::read_to_string(path)?)
    }
}

/// Informazioni sorgente per aggiungere una clip (probe sidecar).
pub struct ClipInfo {
    pub duration_secs: f64,
    pub has_video: bool,
    pub has_audio: bool,
}

pub fn clip_info(path: &Path) -> Result<ClipInfo, MediaError> {
    let probed = probe(path)?;
    Ok(ClipInfo {
        duration_secs: probed.duration_secs().unwrap_or(0.0),
        has_video: probed.video_stream().is_some(),
        has_audio: probed.streams.iter().any(|s| s.codec_type == "audio"),
    })
}

/// Frame singolo reale a un istante sorgente (anteprima editor e punto
/// di trim): FFmpeg sidecar sincrono, RGBA, lato lungo limitato.
pub fn frame_at(path: &Path, source_secs: f64, max_long_side: u32) -> Option<Frame> {
    let info = probe(path).ok()?;
    let video = info.video_stream()?;
    let (w, h) = crate::player::scaled_dims(
        video.width.unwrap_or(0),
        video.height.unwrap_or(0),
        max_long_side.max(2),
    );
    let pos = source_secs.max(0.0);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportPreset {
    Social1080p,
    Social720p,
}

impl ExportPreset {
    pub fn all() -> [ExportPreset; 2] {
        [ExportPreset::Social1080p, ExportPreset::Social720p]
    }
    pub fn label(self) -> &'static str {
        match self {
            ExportPreset::Social1080p => "Social MP4 1080p (1920x1080)",
            ExportPreset::Social720p => "Social MP4 720p (1280x720)",
        }
    }
    pub fn dims(self) -> (u32, u32) {
        match self {
            ExportPreset::Social1080p => (1920, 1080),
            ExportPreset::Social720p => (1280, 720),
        }
    }
}

/// Font di sistema per drawtext, cercato in percorsi noti per piattaforma.
/// Nessun font viene impacchettato: su Windows Arial/Segoe UI sono parte
/// del sistema; su Linux DejaVu/Noto delle distribuzioni comuni. `None`
/// = testo non esportabile su questa macchina (errore onesto in export,
/// mai testo scartato in silenzio).
pub fn find_font() -> Option<PathBuf> {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\arial.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\calibri.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        ]
    };
    candidates.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Escape per un valore dentro un filtro drawtext tra apici singoli.
/// `expansion=none` nel filtro rende `%` letterale.
fn escape_drawtext_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            ':' => out.push_str("\\:"),
            '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

/// Escape percorso font per filtergraph (Windows: `C\:/Windows/...`).
fn escape_filter_path(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

fn drawtext_filter(text: &TextOverlay, font: &Path, frame_height: u32) -> String {
    let fontsize = ((text.size_px as f64 * frame_height as f64 / 1080.0).round() as u32).max(10);
    let y = match text.position {
        TextPosition::Top => "h*0.05".to_string(),
        TextPosition::Center => "(h-text_h)/2".to_string(),
        TextPosition::Bottom => "h-text_h-h*0.05".to_string(),
    };
    format!(
        "drawtext=fontfile='{}':text='{}':expansion=none:fontsize={}:fontcolor=0x{}:\
         x=(w-text_w)/2:y={}:box=1:boxcolor=black@0.5:boxborderw=12",
        escape_filter_path(font),
        escape_drawtext_text(text.text.trim()),
        fontsize,
        text.color_normalized(),
        y
    )
}

/// Piano di export: argomenti FFmpeg completi (senza il nome programma)
/// e comando leggibile da mostrare in UI prima/dopo l'export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportPlan {
    pub args: Vec<String>,
    pub display_command: String,
    pub filter_complex: String,
    pub total_duration_secs: f64,
}

/// Costruzione pura degli argomenti di export: trim/setpts per clip,
/// scale/pad 16:9, fps costanti, concat audio+video, testo per clip e
/// globale via drawtext, traccia audio separata mixata con amix/volume,
/// AAC. Clip senza audio: silenzio generato della durata giusta, cosi'
/// il concat resta allineato. Testo attivo senza font: errore esplicito.
pub fn build_export_plan(
    project: &EditorProject,
    preset: ExportPreset,
    output: &Path,
    font: Option<&Path>,
) -> Result<ExportPlan, MediaError> {
    project.validate()?;
    if project.clips.is_empty() {
        return Err(editor_err("timeline vuota: aggiungi almeno una clip video"));
    }
    if project.any_active_text() && font.is_none() {
        return Err(editor_err(
            "testo presente ma nessun font di sistema trovato: export del \
             testo non disponibile su questa macchina (rimuovi il testo o \
             installa un font Arial/DejaVu)",
        ));
    }
    let (w, h) = preset.dims();
    let total = project.total_duration_secs();
    let mut args: Vec<String> = vec!["-v".into(), "error".into(), "-nostats".into()];
    for clip in &project.clips {
        args.push("-i".into());
        args.push(clip.source.clone());
    }
    let audio_input = project.audio.as_ref().map(|audio| {
        args.push("-i".into());
        args.push(audio.source.clone());
        project.clips.len()
    });

    let mut graph = String::new();
    for (i, clip) in project.clips.iter().enumerate() {
        let (start, end) = (clip.trim_start_secs, clip.trim_end_secs);
        graph.push_str(&format!(
            "[{i}:v]trim=start={start:.3}:end={end:.3},setpts=PTS-STARTPTS,\
             fps={EXPORT_FPS},scale={w}:{h}:force_original_aspect_ratio=decrease,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1"
        ));
        if let Some(text) = clip.text.as_ref().filter(|t| t.is_active()) {
            graph.push(',');
            graph.push_str(&drawtext_filter(text, font.expect("font verificato"), h));
        }
        graph.push_str(&format!("[v{i}];"));
        if clip.has_audio {
            graph.push_str(&format!(
                "[{i}:a]atrim=start={start:.3}:end={end:.3},asetpts=PTS-STARTPTS,\
                 aresample=48000,volume={:.3}[a{i}];",
                clip.effective_volume()
            ));
        } else {
            graph.push_str(&format!(
                "anullsrc=channel_layout=stereo:sample_rate=48000,\
                 atrim=0:{:.3},asetpts=PTS-STARTPTS[a{i}];",
                clip.duration_secs()
            ));
        }
    }
    for i in 0..project.clips.len() {
        graph.push_str(&format!("[v{i}][a{i}]"));
    }
    graph.push_str(&format!(
        "concat=n={}:v=1:a=1[vc][ac];",
        project.clips.len()
    ));
    match project.global_text.as_ref().filter(|t| t.is_active()) {
        Some(text) => graph.push_str(&format!(
            "[vc]{},format=yuv420p[vout];",
            drawtext_filter(text, font.expect("font verificato"), h)
        )),
        None => graph.push_str("[vc]format=yuv420p[vout];"),
    }
    match (&project.audio, audio_input) {
        (Some(audio), Some(idx)) => graph.push_str(&format!(
            "[{idx}:a]atrim=0:{total:.3},asetpts=PTS-STARTPTS,aresample=48000,\
             apad,atrim=0:{total:.3},volume={:.3}[am];\
             [ac][am]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[aout]",
            audio.effective_volume()
        )),
        _ => graph.push_str("[ac]anull[aout]"),
    }

    args.push("-filter_complex".into());
    args.push(graph.clone());
    args.extend(
        [
            "-map",
            "[vout]",
            "-map",
            "[aout]",
            "-c:v",
            "libx264",
            "-crf",
            "18",
            "-preset",
            "medium",
            "-pix_fmt",
            "yuv420p",
            "-r",
            "30",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ar",
            "48000",
            "-movflags",
            "+faststart",
            "-progress",
            "pipe:1",
            "-y",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    args.push(output.display().to_string());

    let display_command = format!(
        "ffmpeg {}",
        args.iter()
            .map(|a| {
                if a.chars().any(|c| c.is_whitespace() || c == ';' || c == '[') {
                    format!("\"{a}\"")
                } else {
                    a.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    );
    Ok(ExportPlan {
        args,
        display_command,
        filter_complex: graph,
        total_duration_secs: total,
    })
}

/// True se il sidecar FFmpeg espone il filtro drawtext (libfreetype).
pub fn ffmpeg_has_drawtext() -> bool {
    Command::new(tools::resolve(tools::Tool::Ffmpeg))
        .args(["-hide_banner", "-filters"])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).contains(" drawtext "))
        .unwrap_or(false)
}

/// Export reale via sidecar, con progresso 0.0..=1.0 dal protocollo
/// `-progress` di FFmpeg. Su errore rimuove l'output parziale e riporta
/// la coda di stderr in forma umana.
pub fn export_with_progress(
    project: &EditorProject,
    preset: ExportPreset,
    output: &Path,
    font: Option<&Path>,
    progress: &mut dyn FnMut(f64),
) -> Result<ExportPlan, MediaError> {
    let plan = build_export_plan(project, preset, output, font)?;
    if project.any_active_text() && !ffmpeg_has_drawtext() {
        return Err(editor_err(
            "il sidecar FFmpeg non espone il filtro drawtext (libfreetype \
             assente): testo non esportabile con questo FFmpeg",
        ));
    }
    let mut child = Command::new(tools::resolve(tools::Tool::Ffmpeg))
        .args(&plan.args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MediaError::ToolMissing("ffmpeg".into())
            } else {
                MediaError::Io(e)
            }
        })?;
    let stderr_tail = child.stderr.take().map(|stderr| {
        std::thread::spawn(move || {
            let mut tail: Vec<String> = Vec::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                tail.push(line);
                if tail.len() > 8 {
                    tail.remove(0);
                }
            }
            tail.join("\n")
        })
    });
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(value) = line
                .strip_prefix("out_time_ms=")
                .or_else(|| line.strip_prefix("out_time_us="))
                && let Ok(micros) = value.trim().parse::<i64>()
                && plan.total_duration_secs > 0.0
            {
                let done = micros as f64 / 1_000_000.0;
                progress((done / plan.total_duration_secs).clamp(0.0, 1.0));
            }
            if line.trim() == "progress=end" {
                progress(1.0);
            }
        }
    }
    let status = child.wait()?;
    let stderr = stderr_tail.and_then(|h| h.join().ok()).unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(output);
        return Err(editor_err(format!(
            "export FFmpeg fallito ({}): {}",
            status,
            stderr.trim()
        )));
    }
    progress(1.0);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_project() -> EditorProject {
        let mut p = EditorProject::new("demo");
        p.add_clip(Path::new("/media/a.mp4"), 10.0, true).unwrap();
        p.add_clip(Path::new("/media/b.mp4"), 8.0, false).unwrap();
        p.set_trim(0, 1.0, 5.0).unwrap();
        p.set_trim(1, 0.0, 3.0).unwrap();
        p
    }

    #[test]
    fn operazioni_timeline_e_durata() {
        let mut p = demo_project();
        assert_eq!(p.total_duration_secs(), 7.0);
        assert_eq!(p.clip_timeline_start(1), 4.0);
        assert_eq!(p.clip_at_timeline(5.0), Some((1, 1.0)));
        assert_eq!(p.clip_at_timeline(0.0), Some((0, 1.0)));

        // Split al playhead: 7 s totali invariati, clip in piu'.
        let second = p.split_at_timeline(2.0).unwrap();
        assert_eq!(second, 1);
        assert_eq!(p.clips.len(), 3);
        assert_eq!(p.total_duration_secs(), 7.0);
        assert_eq!(p.clips[0].trim_end_secs, 3.0);
        assert_eq!(p.clips[1].trim_start_secs, 3.0);
        // Split sul bordo: errore, non clip vuota.
        assert!(p.split_at_timeline(0.0).is_err());
        assert!(p.split_at_timeline(7.0).is_err());

        // Duplica, riordina, rimuovi.
        p.duplicate_clip(2).unwrap();
        assert_eq!(p.clips.len(), 4);
        assert_ne!(p.clips[2].id, p.clips[3].id);
        assert!(p.move_clip(3, -1));
        assert!(!p.move_clip(0, -1));
        assert!(!p.move_clip(3, 1));
        p.remove_clip(3).unwrap();
        assert_eq!(p.clips.len(), 3);

        // Trim invalidi rifiutati senza modificare la clip.
        assert!(p.set_trim(0, -1.0, 4.0).is_err());
        assert!(p.set_trim(0, 4.0, 4.05).is_err());
        assert!(p.set_trim(0, 0.0, 99.0).is_err());
        assert_eq!(p.clips[0].trim_start_secs, 1.0);
    }

    #[test]
    fn progetto_json_roundtrip_e_validazione() {
        let mut p = demo_project();
        p.clips[0].volume = 0.5;
        p.clips[0].text = Some(TextOverlay {
            text: "Titolo clip".into(),
            position: TextPosition::Top,
            size_px: 72,
            color_hex: "FFD400".into(),
        });
        p.global_text = Some(TextOverlay {
            text: "Ancora".into(),
            ..Default::default()
        });
        p.set_audio_track(Path::new("/media/musica.mp3"), 30.0)
            .unwrap();
        p.audio.as_mut().unwrap().volume = 0.3;
        let json = p.to_json().unwrap();
        let back = EditorProject::from_json(&json).unwrap();
        assert_eq!(p, back);
        assert_eq!(back.effective_text(0).unwrap().text, "Titolo clip");
        assert_eq!(back.effective_text(1).unwrap().text, "Ancora");

        let future = json.replace("\"schema_version\": 1", "\"schema_version\": 99");
        assert!(EditorProject::from_json(&future).is_err());
        assert!(EditorProject::from_json("{rotto").is_err());
        let mut bad = p.clone();
        bad.clips[0].volume = 9.0;
        assert!(bad.validate().is_err());
        let mut bad_color = p.clone();
        bad_color.global_text.as_mut().unwrap().color_hex = "rosso".into();
        assert!(bad_color.validate().is_err());
    }

    #[test]
    fn piano_export_completo_puro() {
        let mut p = demo_project();
        p.clips[0].volume = 0.5;
        p.clips[1].muted = true;
        p.clips[1].text = Some(TextOverlay {
            text: "L'inizio: 100%".into(),
            position: TextPosition::Center,
            size_px: 64,
            color_hex: "FFD400".into(),
        });
        p.global_text = Some(TextOverlay {
            text: "Ancora Media Suite".into(),
            ..Default::default()
        });
        p.set_audio_track(Path::new("/media/musica.mp3"), 30.0)
            .unwrap();
        p.audio.as_mut().unwrap().volume = 0.25;

        let font = Path::new("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf");
        let plan = build_export_plan(
            &p,
            ExportPreset::Social720p,
            Path::new("/tmp/out.mp4"),
            Some(font),
        )
        .unwrap();
        let g = &plan.filter_complex;
        assert!(g.contains("[0:v]trim=start=1.000:end=5.000,setpts=PTS-STARTPTS"));
        assert!(g.contains("fps=30,scale=1280:720:force_original_aspect_ratio=decrease"));
        assert!(g.contains("pad=1280:720:(ow-iw)/2:(oh-ih)/2"));
        assert!(g.contains("[0:a]atrim=start=1.000:end=5.000"));
        assert!(g.contains("volume=0.500"));
        // Clip muta/senza audio: silenzio generato, concat allineato.
        assert!(g.contains("anullsrc=channel_layout=stereo:sample_rate=48000"));
        assert!(g.contains("[v0][a0][v1][a1]concat=n=2:v=1:a=1[vc][ac]"));
        // Testo clip + globale con escape di apostrofo/due punti.
        assert!(g.contains("drawtext=fontfile='/usr/share/fonts"));
        assert!(g.contains(r"text='L\'inizio\: 100%'"));
        assert!(g.contains("expansion=none"));
        assert!(g.contains("fontcolor=0xFFD400"));
        assert!(g.contains("y=(h-text_h)/2"));
        assert!(g.contains("text='Ancora Media Suite'"));
        // Audio separato: amix con volume, tagliato alla durata totale.
        assert!(g.contains("[2:a]atrim=0:7.000"));
        assert!(g.contains("volume=0.250"));
        assert!(g.contains("amix=inputs=2:duration=first:dropout_transition=0:normalize=0"));
        assert_eq!(plan.total_duration_secs, 7.0);
        assert!(plan.display_command.starts_with("ffmpeg "));
        assert!(plan.args.contains(&"libx264".to_string()));
        assert!(plan.args.contains(&"aac".to_string()));
        assert_eq!(plan.args.last().unwrap(), "/tmp/out.mp4");

        // 1080p: dimensioni e fontsize scalata.
        let plan1080 = build_export_plan(
            &p,
            ExportPreset::Social1080p,
            Path::new("/tmp/out.mp4"),
            Some(font),
        )
        .unwrap();
        assert!(plan1080.filter_complex.contains("scale=1920:1080"));
        assert!(plan1080.filter_complex.contains("fontsize=64"));

        // Testo senza font: errore onesto, niente export senza testo.
        let err = build_export_plan(
            &p,
            ExportPreset::Social720p,
            Path::new("/tmp/out.mp4"),
            None,
        )
        .unwrap_err();
        assert!(err.to_string().contains("font"), "{err}");

        // Senza testo e senza audio separato: niente drawtext/amix.
        let plain = demo_project();
        let plan = build_export_plan(
            &plain,
            ExportPreset::Social720p,
            Path::new("/tmp/out.mp4"),
            None,
        )
        .unwrap();
        assert!(!plan.filter_complex.contains("drawtext"));
        assert!(!plan.filter_complex.contains("amix"));
        assert!(plan.filter_complex.contains("[ac]anull[aout]"));

        // Timeline vuota: errore.
        assert!(
            build_export_plan(
                &EditorProject::default(),
                ExportPreset::Social720p,
                Path::new("/tmp/out.mp4"),
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn escape_font_windows() {
        assert_eq!(
            escape_filter_path(Path::new(r"C:\Windows\Fonts\arial.ttf")),
            "C\\:/Windows/Fonts/arial.ttf"
        );
    }
}
