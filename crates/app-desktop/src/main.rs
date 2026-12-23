// Niente finestra console su Windows: subsystem GUI. Senza questo attributo
// Windows apre un terminale accanto all'app e chiuderlo uccide l'app
// (bug riportato dall'utente su alpha.1). La CLI resta con console.
#![cfg_attr(windows, windows_subsystem = "windows")]

//! Suite desktop (egui/eframe): Libreria | Player | Editor | Strumenti.
//! Zero logica di business: scan, player, editor, batch e JSON
//! arrivano da core-media/core-project; qui solo presentazione,
//! selezione, conferme e navigazione.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_media::convert::Preset;
use core_media::editor::{
    EditorProject, ExportPreset, TextOverlay, TextPosition, build_export_plan,
    export_with_progress, find_font, frame_at,
};
use core_media::player::{AudioTap, PlayerEngine, Playlist, SPEEDS, format_time};
use core_media::preset::PresetSpec;
use core_media::scan::ScannedAsset;
use core_media::suite;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui;

/// Nome italiano del tipo asset per la UI.
fn kind_label(kind: core_project::AssetKind) -> &'static str {
    match kind {
        core_project::AssetKind::Video => "Video",
        core_project::AssetKind::Audio => "Audio",
        core_project::AssetKind::Image => "Foto",
        core_project::AssetKind::Subtitle => "Sottotitoli",
        core_project::AssetKind::Other => "Altro",
    }
}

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
    EditorShot,
    ToolsShot,
    Done,
}

#[derive(Default)]
struct VisualShared {
    grid_done: bool,
    hover_done: bool,
    player_done: bool,
    editor_done: bool,
    tools_done: bool,
    error: Option<String>,
}

const VISUAL_TIMEOUT_SECS: u64 = 60;
/// Frame di attesa dopo scan/hover prima della cattura: le texture sono
/// caricate in modo sincrono, bastano pochi pass per layout e upload GPU.
const VISUAL_SETTLE_FRAMES: u32 = 10;

/// kind: 0=griglia, 1=hover, 2=player, 3=editor, 4=strumenti.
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
                3 => guard.editor_done = true,
                4 => guard.tools_done = true,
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
    Editor,
    Tools,
}

/// Stato lavoro batch condiviso col thread che esegue i sidecar.
#[derive(Clone, Default)]
struct JobUiState {
    running: bool,
    progress: f32,
    message: String,
    report: Vec<String>,
}

/// Stato UI Strumenti: selezione, preset scelto, destinazione,
/// conferme esplicite e report. Conversione, pulizia e JSON stanno
/// in core-media::suite; qui nessuna logica media.
struct ToolsUi {
    selected: HashSet<PathBuf>,
    preset: Preset,
    imported_preset: Option<PresetSpec>,
    use_imported: bool,
    /// Il preset importato e' codice (argomenti FFmpeg): uso solo
    /// dopo conferma esplicita dell'utente.
    imported_confirmed: bool,
    dest_dir: Option<PathBuf>,
    overwrite: bool,
    confirm_overwrite: bool,
    confirm_clean: bool,
    manifest_name: String,
    status: String,
    report: Vec<String>,
    job: Arc<Mutex<JobUiState>>,
}

impl Default for ToolsUi {
    fn default() -> Self {
        Self {
            selected: HashSet::new(),
            preset: Preset::SocialMp4,
            imported_preset: None,
            use_imported: false,
            imported_confirmed: false,
            dest_dir: None,
            overwrite: false,
            confirm_overwrite: false,
            confirm_clean: false,
            manifest_name: "progetto".into(),
            status: String::new(),
            report: Vec::new(),
            job: Arc::new(Mutex::new(JobUiState::default())),
        }
    }
}

impl ToolsUi {
    /// Preset effettivo da passare al core, se utilizzabile.
    fn active_spec(&self) -> Option<PresetSpec> {
        if self.use_imported {
            if self.imported_confirmed {
                self.imported_preset.clone()
            } else {
                None
            }
        } else {
            Some(self.preset.spec())
        }
    }
}

/// Stato export editor condiviso col thread che esegue il sidecar.
#[derive(Clone, Default)]
struct ExportUiState {
    running: bool,
    progress: f32,
    message: String,
    command: String,
}

/// Stato UI dell'editor: modello, operazioni ed export stanno in
/// core-media::editor; qui solo selezione, playhead, texture anteprima
/// frame-based e presentazione.
struct EditorUi {
    project: EditorProject,
    selected: usize,
    playhead_secs: f64,
    preview_texture: Option<egui::TextureHandle>,
    preview_key: String,
    /// Punto di trim da mostrare in anteprima (clip, istante sorgente).
    preview_override: Option<(usize, f64)>,
    last_preview_refresh: Instant,
    preset: ExportPreset,
    status: String,
    font: Option<PathBuf>,
    export_state: Arc<Mutex<ExportUiState>>,
}

impl Default for EditorUi {
    fn default() -> Self {
        Self {
            project: EditorProject::default(),
            selected: 0,
            playhead_secs: 0.0,
            preview_texture: None,
            preview_key: String::new(),
            preview_override: None,
            last_preview_refresh: Instant::now() - Duration::from_secs(1),
            preset: ExportPreset::Social1080p,
            status: String::new(),
            font: find_font(),
            export_state: Arc::new(Mutex::new(ExportUiState::default())),
        }
    }
}

impl EditorUi {
    /// Clip e istante sorgente da mostrare in anteprima: punto di trim
    /// se impostato, altrimenti playhead sulla timeline.
    fn preview_point(&self) -> Option<(usize, f64)> {
        if let Some((index, secs)) = self.preview_override
            && index < self.project.clips.len()
        {
            return Some((index, secs));
        }
        self.project.clip_at_timeline(self.playhead_secs)
    }

    /// Ricarica il frame reale di anteprima dal core se il punto e'
    /// cambiato (throttle durante il trascinamento degli slider).
    fn refresh_preview(&mut self, ctx: &egui::Context, force: bool) {
        let Some((index, secs)) = self.preview_point() else {
            return;
        };
        let clip = &self.project.clips[index];
        let key = format!("{}|{secs:.2}", clip.source);
        if key == self.preview_key {
            return;
        }
        if !force && self.last_preview_refresh.elapsed() < Duration::from_millis(150) {
            ctx.request_repaint_after(Duration::from_millis(160));
            return;
        }
        self.last_preview_refresh = Instant::now();
        self.preview_key = key;
        if let Some(frame) = frame_at(Path::new(&clip.source), secs, 640) {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [frame.width as usize, frame.height as usize],
                &frame.rgba,
            );
            match &mut self.preview_texture {
                Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.preview_texture = Some(ctx.load_texture(
                        "editor-preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ))
                }
            }
        }
    }

    fn clamp_selection(&mut self) {
        if self.selected >= self.project.clips.len() {
            self.selected = self.project.clips.len().saturating_sub(1);
        }
        self.playhead_secs = self
            .playhead_secs
            .clamp(0.0, self.project.total_duration_secs());
        if let Some((index, _)) = self.preview_override
            && index >= self.project.clips.len()
        {
            self.preview_override = None;
        }
    }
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
    editor: EditorUi,
    tools: ToolsUi,
    help_open: bool,
    style_applied: bool,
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
            editor: EditorUi::default(),
            tools: ToolsUi::default(),
            help_open: false,
            style_applied: false,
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
                self.tools.selected.clear();
            }
            return;
        }
        let previous: HashSet<PathBuf> = self.assets.iter().map(|a| a.path.clone()).collect();
        self.tools.selected = assets
            .iter()
            .map(|a| a.path.clone())
            .filter(|path| !previous.contains(path) || self.tools.selected.contains(path))
            .collect();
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
        if self.player.is_none() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.heading("Nessun media in riproduzione");
                ui.label("Dalla Libreria premi Riproduci (o fai doppio click)");
                ui.label("su un video o un audio: la playlist sara' composta");
                ui.label("dagli asset video/audio correnti in griglia.");
                ui.add_space(8.0);
                if ui
                    .add(egui::Button::new("Vai alla Libreria").min_size(egui::vec2(160.0, 34.0)))
                    .clicked()
                {
                    self.view = View::Library;
                }
            });
            return;
        }
        let Some(player) = &mut self.player else {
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
        let mut editor_request = false;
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
            let editor_label = if is_video {
                "Aggiungi a timeline"
            } else {
                "Imposta audio editor"
            };
            if ui.button(editor_label).clicked() {
                editor_request = true;
            }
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
        if editor_request {
            let current = self
                .player
                .as_ref()
                .and_then(|p| p.playlist.current().map(Path::to_path_buf));
            if let Some(path) = current {
                if is_video {
                    self.add_to_timeline(&path);
                } else {
                    self.set_editor_audio(&path);
                }
            }
        }
    }
}

impl AssetBrowser {
    /// Aggiunge un video alla timeline editor (probe e modello nel core)
    /// e mostra l'editor. Da griglia e da player.
    fn add_to_timeline(&mut self, path: &Path) {
        match core_media::editor::clip_info(path) {
            Ok(info) if info.has_video => {
                match self
                    .editor
                    .project
                    .add_clip(path, info.duration_secs, info.has_audio)
                {
                    Ok(_) => {
                        let last = self.editor.project.clips.len() - 1;
                        self.editor.selected = last;
                        self.editor.playhead_secs = self.editor.project.clip_timeline_start(last);
                        self.editor.preview_override = None;
                        self.editor.status = format!(
                            "Aggiunta a timeline: {} (totale {})",
                            path.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                            format_time(self.editor.project.total_duration_secs())
                        );
                        if let Some(player) = &mut self.player {
                            player.engine.pause();
                        }
                        self.view = View::Editor;
                    }
                    Err(e) => self.editor.status = format!("{e}"),
                }
            }
            Ok(_) => {
                self.editor.status =
                    "Solo i video vanno in timeline; per l'audio usa Imposta audio editor".into();
                self.view = View::Editor;
            }
            Err(e) => {
                self.editor.status = format!("Lettura file fallita: {e}");
                self.view = View::Editor;
            }
        }
    }

    /// Imposta la traccia audio separata dell'editor da libreria/player.
    fn set_editor_audio(&mut self, path: &Path) {
        match core_media::editor::clip_info(path) {
            Ok(info) if info.has_audio => {
                match self
                    .editor
                    .project
                    .set_audio_track(path, info.duration_secs)
                {
                    Ok(()) => {
                        self.editor.status = format!(
                            "Traccia audio editor: {}",
                            path.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        );
                    }
                    Err(e) => self.editor.status = format!("{e}"),
                }
            }
            Ok(_) => self.editor.status = "Il file non ha una traccia audio".into(),
            Err(e) => self.editor.status = format!("Lettura file fallita: {e}"),
        }
        self.view = View::Editor;
    }

    /// Vista editor: anteprima frame-based + timeline + export.
    /// Solo presentazione; modello/operazioni/export nel core.
    fn show_editor(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.editor.clamp_selection();
        self.editor.refresh_preview(ctx, false);
        let ed = &mut self.editor;
        ui.horizontal(|ui| {
            ui.heading("Editor");
            ui.label(format!(
                "{} clip | durata totale {}",
                ed.project.clips.len(),
                format_time(ed.project.total_duration_secs())
            ));
        });
        if !ed.status.is_empty() {
            ui.label(&ed.status);
        }
        // Finestra larga: anteprima a sinistra, timeline a destra.
        // Finestra piccola: tutto impilato con scroll, niente tagli.
        if ui.available_width() >= 920.0 {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(530.0);
                    editor_preview(ed, ui);
                    editor_playhead(ed, ui);
                    ui.separator();
                    editor_export(ed, ui, ctx);
                });
                ui.separator();
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("editor-side")
                        .show(ui, |ui| {
                            editor_timeline(ed, ui);
                        });
                });
            });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("editor-narrow")
                .show(ui, |ui| {
                    editor_preview(ed, ui);
                    editor_playhead(ed, ui);
                    ui.separator();
                    editor_export(ed, ui, ctx);
                    ui.separator();
                    editor_timeline(ed, ui);
                });
        }
    }
}

/// Anteprima composizione frame-based dichiarata: frame reale al
/// playhead/punto trim + testo disegnato da egui. Non e' riproduzione
/// in tempo reale della timeline (limite in docs/editor.md).
fn editor_preview(ed: &mut EditorUi, ui: &mut egui::Ui) {
    let width = ui.available_width().min(530.0);
    let height = width * 9.0 / 16.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, egui::Color32::BLACK);
    if ed.project.clips.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Timeline vuota: dalla Libreria premi\nAggiungi a timeline su un video",
            egui::FontId::proportional(16.0),
            egui::Color32::WHITE,
        );
        return;
    }
    if let Some(tex) = &ed.preview_texture {
        let [tw, th] = tex.resolution();
        let scale = (rect.width() / tw as f32).min(rect.height() / th as f32);
        let size = egui::vec2(tw as f32 * scale, th as f32 * scale);
        let img_rect = egui::Rect::from_center_size(rect.center(), size);
        painter.image(
            tex.id(),
            img_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
    if let Some((index, _)) = ed.preview_point()
        && let Some(text) = ed.project.effective_text(index)
    {
        let font_size = (text.size_px as f32 * rect.height() / 1080.0).max(12.0);
        let color = parse_hex_color(&text.color_hex);
        let y = match text.position {
            TextPosition::Top => rect.top() + rect.height() * 0.05 + font_size / 2.0,
            TextPosition::Center => rect.center().y,
            TextPosition::Bottom => rect.bottom() - rect.height() * 0.05 - font_size / 2.0,
        };
        let pos = egui::pos2(rect.center().x, y);
        let galley = painter.layout_no_wrap(
            text.text.trim().to_string(),
            egui::FontId::proportional(font_size),
            color,
        );
        let text_rect = egui::Rect::from_center_size(pos, galley.size()).expand(6.0);
        painter.rect_filled(
            text_rect,
            4.0,
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 128),
        );
        painter.galley(pos - galley.size() / 2.0, galley, egui::Color32::WHITE);
    }
    ui.small(
        "Anteprima frame-based: frame reale al playhead o al punto di trim, \
         testo disegnato sopra. Non e' riproduzione composizione in tempo reale.",
    );
}

fn parse_hex_color(hex: &str) -> egui::Color32 {
    let h = hex.trim().trim_start_matches('#');
    let value = u32::from_str_radix(h, 16).unwrap_or(0xFF_FFFF);
    egui::Color32::from_rgb(
        ((value >> 16) & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        (value & 0xFF) as u8,
    )
}

fn editor_playhead(ed: &mut EditorUi, ui: &mut egui::Ui) {
    let total = ed.project.total_duration_secs();
    ui.horizontal(|ui| {
        ui.label(format!("Playhead {}", format_time(ed.playhead_secs)));
        let slider_w = (ui.available_width() - 70.0).max(120.0);
        let resp = ui.add_sized(
            [slider_w, 20.0],
            egui::Slider::new(&mut ed.playhead_secs, 0.0..=total.max(0.1)).show_value(false),
        );
        if resp.changed() {
            ed.preview_override = None;
            if let Some((index, _)) = ed.project.clip_at_timeline(ed.playhead_secs) {
                ed.selected = index;
            }
        }
        ui.label(format_time(total));
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !ed.project.clips.is_empty(),
                egui::Button::new("Dividi al playhead"),
            )
            .clicked()
        {
            match ed.project.split_at_timeline(ed.playhead_secs) {
                Ok(index) => {
                    ed.selected = index;
                    ed.preview_override = None;
                    ed.status =
                        format!("Clip divisa al playhead {}", format_time(ed.playhead_secs));
                }
                Err(e) => ed.status = format!("{e}"),
            }
        }
        if ui.button("Salva progetto JSON...").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Salva progetto editor")
                .set_file_name("progetto-editor.json")
                .add_filter("JSON", &["json"])
                .save_file()
            {
                ed.status = match ed.project.save_to(&path) {
                    Ok(()) => format!("Progetto salvato: {}", path.display()),
                    Err(e) => format!("Salvataggio fallito: {e}"),
                };
            }
        }
        if ui.button("Carica progetto JSON...").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Carica progetto editor")
                .add_filter("JSON", &["json"])
                .pick_file()
            {
                match EditorProject::load_from(&path) {
                    Ok(project) => {
                        ed.project = project;
                        ed.selected = 0;
                        ed.playhead_secs = 0.0;
                        ed.preview_override = None;
                        ed.preview_key.clear();
                        ed.status = format!("Progetto caricato: {}", path.display());
                    }
                    Err(e) => ed.status = format!("Caricamento fallito: {e}"),
                }
            }
        }
    });
}

const TEXT_COLORS: [(&str, &str); 5] = [
    ("Bianco", "FFFFFF"),
    ("Nero", "000000"),
    ("Giallo", "FFD400"),
    ("Rosso", "FF3B30"),
    ("Ciano", "00D4FF"),
];

fn text_controls(ui: &mut egui::Ui, label: &str, slot: &mut Option<TextOverlay>) {
    let mut enabled = slot.is_some();
    if ui.checkbox(&mut enabled, label).changed() {
        *slot = enabled.then(TextOverlay::default);
    }
    if let Some(text) = slot {
        ui.horizontal(|ui| {
            ui.label("Testo");
            ui.text_edit_singleline(&mut text.text);
        });
        ui.horizontal(|ui| {
            ui.label("Posizione");
            for position in TextPosition::all() {
                ui.radio_value(&mut text.position, position, position.label());
            }
        });
        ui.horizontal(|ui| {
            ui.label("Dimensione");
            ui.add(egui::Slider::new(&mut text.size_px, 16..=120).suffix(" px"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Colore");
            for (name, hex) in TEXT_COLORS {
                if ui.selectable_label(text.color_hex == hex, name).clicked() {
                    text.color_hex = hex.to_string();
                }
            }
        });
    }
}

fn editor_timeline(ed: &mut EditorUi, ui: &mut egui::Ui) {
    ui.heading("Timeline");
    if ed.project.clips.is_empty() {
        ui.label("Nessuna clip. Aggiungi video dalla Libreria o dal Player.");
    }
    enum Action {
        Select(usize),
        Move(usize, isize),
        Duplicate(usize),
        Remove(usize),
    }
    let mut action: Option<Action> = None;
    for (i, clip) in ed.project.clips.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(ed.selected == i, format!("{}. {}", i + 1, clip.file_name()))
                .clicked()
            {
                action = Some(Action::Select(i));
            }
            ui.small(format!(
                "trim {:.1}-{:.1} s | {:.1} s{}",
                clip.trim_start_secs,
                clip.trim_end_secs,
                clip.duration_secs(),
                if clip.muted { " | muto" } else { "" }
            ));
            if ui.small_button("Su").clicked() {
                action = Some(Action::Move(i, -1));
            }
            if ui.small_button("Giu'").clicked() {
                action = Some(Action::Move(i, 1));
            }
            if ui.small_button("Duplica").clicked() {
                action = Some(Action::Duplicate(i));
            }
            if ui.small_button("Rimuovi").clicked() {
                action = Some(Action::Remove(i));
            }
        });
    }
    match action {
        Some(Action::Select(i)) => {
            ed.selected = i;
            ed.playhead_secs = ed.project.clip_timeline_start(i);
            ed.preview_override = None;
        }
        Some(Action::Move(i, delta)) => {
            if ed.project.move_clip(i, delta) {
                ed.selected = (i as isize + delta) as usize;
                ed.preview_override = None;
            }
        }
        Some(Action::Duplicate(i)) => match ed.project.duplicate_clip(i) {
            Ok(_) => {
                ed.selected = i + 1;
                ed.status = "Clip duplicata".into();
            }
            Err(e) => ed.status = format!("{e}"),
        },
        Some(Action::Remove(i)) => match ed.project.remove_clip(i) {
            Ok(_) => {
                ed.preview_override = None;
                ed.status = "Clip rimossa".into();
            }
            Err(e) => ed.status = format!("{e}"),
        },
        None => {}
    }
    ed.clamp_selection();

    if let Some(clip) = ed.project.clips.get(ed.selected).cloned() {
        ui.separator();
        ui.heading(format!("Clip {}: {}", ed.selected + 1, clip.file_name()));
        let (mut start, mut end) = (clip.trim_start_secs, clip.trim_end_secs);
        let mut trim_changed: Option<f64> = None;
        ui.horizontal(|ui| {
            ui.label("Trim inizio");
            let r1 = ui.add(
                egui::Slider::new(&mut start, 0.0..=clip.source_duration_secs).show_value(false),
            );
            let r2 = ui.add(
                egui::DragValue::new(&mut start)
                    .speed(0.05)
                    .range(0.0..=clip.source_duration_secs)
                    .suffix(" s"),
            );
            if r1.changed() || r2.changed() {
                trim_changed = Some(start);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Trim fine");
            let r1 = ui.add(
                egui::Slider::new(&mut end, 0.0..=clip.source_duration_secs).show_value(false),
            );
            let r2 = ui.add(
                egui::DragValue::new(&mut end)
                    .speed(0.05)
                    .range(0.0..=clip.source_duration_secs)
                    .suffix(" s"),
            );
            if r1.changed() || r2.changed() {
                trim_changed = Some((end - 0.05).max(0.0));
            }
        });
        if let Some(preview_secs) = trim_changed {
            match ed.project.set_trim(ed.selected, start, end) {
                Ok(()) => {
                    // Anteprima frame reale esattamente al punto di trim.
                    ed.preview_override = Some((ed.selected, preview_secs));
                    ed.status.clear();
                }
                Err(e) => ed.status = format!("{e}"),
            }
        }
        let selected = ed.selected;
        ui.horizontal(|ui| {
            ui.label("Volume clip");
            ui.add(
                egui::Slider::new(&mut ed.project.clips[selected].volume, 0.0..=1.5)
                    .show_value(true),
            );
            ui.checkbox(&mut ed.project.clips[selected].muted, "Muto");
        });
        text_controls(
            ui,
            "Testo su questa clip",
            &mut ed.project.clips[selected].text,
        );
    }

    ui.separator();
    text_controls(
        ui,
        "Testo globale (tutto il video)",
        &mut ed.project.global_text,
    );

    ui.separator();
    ui.heading("Traccia audio separata");
    match &mut ed.project.audio {
        Some(audio) => {
            ui.label(audio.file_name());
            ui.horizontal(|ui| {
                ui.label("Volume audio");
                ui.add(egui::Slider::new(&mut audio.volume, 0.0..=1.5).show_value(true));
                ui.checkbox(&mut audio.muted, "Muto");
            });
            if ui.button("Rimuovi traccia audio").clicked() {
                ed.project.audio = None;
                ed.status = "Traccia audio rimossa".into();
            }
        }
        None => {
            ui.label(
                "Nessuna: dalla Libreria premi Audio editor su un file audio. \
                 In export viene mixata (amix) con l'audio delle clip.",
            );
        }
    }
}

fn editor_export(ed: &mut EditorUi, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.heading("Export social");
    ui.horizontal(|ui| {
        for preset in ExportPreset::all() {
            ui.radio_value(&mut ed.preset, preset, preset.label());
        }
    });
    match &ed.font {
        Some(font) => ui.small(format!("Font testo (sistema): {}", font.display())),
        None => ui.small(
            "Nessun font di sistema trovato: export con testo disabilitato \
             (errore esplicito, mai testo scartato in silenzio).",
        ),
    };
    // Comando FFmpeg trasparente, mostrato prima dell'export.
    let plan = build_export_plan(
        &ed.project,
        ed.preset,
        Path::new("export.mp4"),
        ed.font.as_deref(),
    );
    egui::ScrollArea::both()
        .id_salt("export-command")
        .max_height(58.0)
        .show(ui, |ui| match &plan {
            Ok(plan) => {
                ui.monospace(&plan.display_command);
            }
            Err(e) => {
                ui.label(format!("Export non pronto: {e}"));
            }
        });
    let state = ed
        .export_state
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    if state.running {
        ctx.request_repaint_after(Duration::from_millis(100));
        ui.add(egui::ProgressBar::new(state.progress).show_percentage());
    }
    if !state.message.is_empty() {
        ui.label(&state.message);
    }
    let can_export = !state.running && plan.is_ok();
    if ui
        .add_enabled(
            can_export,
            egui::Button::new("Esporta MP4...").min_size(egui::vec2(150.0, 32.0)),
        )
        .clicked()
        && let Some(path) = rfd::FileDialog::new()
            .set_title("Esporta video MP4")
            .set_file_name("export.mp4")
            .add_filter("MP4", &["mp4"])
            .save_file()
    {
        let output = path.with_extension("mp4");
        let project = ed.project.clone();
        let preset = ed.preset;
        let font = ed.font.clone();
        let shared = Arc::clone(&ed.export_state);
        if let Ok(mut guard) = shared.lock() {
            guard.running = true;
            guard.progress = 0.0;
            guard.message = format!("Export in corso: {}", output.display());
            guard.command = plan
                .as_ref()
                .map(|p| p.display_command.clone())
                .unwrap_or_default();
        }
        std::thread::spawn(move || {
            let progress_shared = Arc::clone(&shared);
            let result =
                export_with_progress(&project, preset, &output, font.as_deref(), &mut |p| {
                    if let Ok(mut guard) = progress_shared.lock() {
                        guard.progress = p as f32;
                    }
                });
            if let Ok(mut guard) = shared.lock() {
                guard.running = false;
                guard.message = match result {
                    Ok(plan) => {
                        guard.progress = 1.0;
                        guard.command = plan.display_command;
                        format!("Export completato: {}", output.display())
                    }
                    Err(e) => format!("Export fallito: {e}"),
                };
            }
        });
    }
}

impl AssetBrowser {
    fn selected_assets(&self) -> Vec<ScannedAsset> {
        self.assets
            .iter()
            .filter(|a| self.tools.selected.contains(&a.path))
            .cloned()
            .collect()
    }

    /// Avvia un batch del core su thread separato: progresso e report
    /// tornano nello stato condiviso, la UI resta reattiva.
    fn start_job<F>(&mut self, label: &str, total: usize, work: F)
    where
        F: FnOnce(&mut dyn FnMut(usize, usize, &str)) -> suite::BatchReport + Send + 'static,
    {
        let shared = Arc::clone(&self.tools.job);
        if let Ok(mut guard) = shared.lock() {
            guard.running = true;
            guard.progress = 0.0;
            guard.message = format!("{label}: avvio su {total} file...");
            guard.report.clear();
        }
        self.tools.status = format!("{label} in corso...");
        let label = label.to_string();
        std::thread::spawn(move || {
            let progress_shared = Arc::clone(&shared);
            let label_progress = label.clone();
            let report = work(&mut |done, total, name| {
                if let Ok(mut guard) = progress_shared.lock() {
                    guard.progress = if total == 0 {
                        1.0
                    } else {
                        done as f32 / total as f32
                    };
                    guard.message = if name.is_empty() {
                        format!("{label_progress}: {done}/{total}")
                    } else {
                        format!("{label_progress}: {done}/{total} - {name}")
                    };
                }
            });
            if let Ok(mut guard) = shared.lock() {
                guard.running = false;
                guard.progress = 1.0;
                guard.message = report.summary(&label);
                guard.report = report.lines();
            }
        });
    }

    /// Vista Strumenti: convertitore batch, MetaFix Social Clean,
    /// preset e manifest JSON sugli asset selezionati in Libreria.
    /// Solo presentazione e conferme: le operazioni stanno nel core.
    fn show_tools(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Strumenti");
        ui.label(
            "Converti, pulisci i metadati ed esporta preset/manifest \
             sugli asset selezionati. Le operazioni lunghe mostrano \
             progresso e report per-file; niente viene sovrascritto o \
             modificato senza conferma esplicita.",
        );
        if self.assets.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.heading("Nessun asset caricato");
                ui.label("Carica prima video, audio o foto dalla Libreria:");
                ui.label("poi qui potrai selezionarli e usare gli strumenti.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new("Apri cartella...").min_size(egui::vec2(150.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.open_folder_dialog(ctx);
                    }
                    if ui
                        .add(
                            egui::Button::new("Aggiungi file...").min_size(egui::vec2(150.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.add_files_dialog(ctx);
                    }
                });
            });
            return;
        }

        let job = self.tools.job.lock().map(|g| g.clone()).unwrap_or_default();
        if job.running {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let selected = self.selected_assets();
        let convertible: Vec<PathBuf> = selected
            .iter()
            .filter(|a| suite::is_convertible(a.kind))
            .map(|a| a.path.clone())
            .collect();
        let cleanable: Vec<PathBuf> = selected
            .iter()
            .filter(|a| suite::is_cleanable(a.kind))
            .map(|a| a.path.clone())
            .collect();

        egui::ScrollArea::vertical()
            .id_salt("tools-scroll")
            .show(ui, |ui| {
                ui.separator();
                ui.heading(format!(
                    "1. Asset selezionati: {} di {}",
                    selected.len(),
                    self.assets.len()
                ));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Seleziona tutti").clicked() {
                        self.tools.selected =
                            self.assets.iter().map(|a| a.path.clone()).collect();
                    }
                    if ui.button("Deseleziona tutti").clicked() {
                        self.tools.selected.clear();
                    }
                    if ui.button("Torna alla Libreria").clicked() {
                        self.view = View::Library;
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("tools-assets")
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for asset in &self.assets {
                            let mut checked = self.tools.selected.contains(&asset.path);
                            let name = asset
                                .path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let label = format!(
                                "{name} ({}, {:.1} MB)",
                                kind_label(asset.kind),
                                asset.size_bytes as f64 / 1_000_000.0
                            );
                            if ui.checkbox(&mut checked, label).changed() {
                                if checked {
                                    self.tools.selected.insert(asset.path.clone());
                                } else {
                                    self.tools.selected.remove(&asset.path);
                                }
                                self.tools.confirm_clean = false;
                                self.tools.confirm_overwrite = false;
                            }
                        }
                    });

                ui.separator();
                ui.heading("2. Convertitore batch");
                ui.label(format!(
                    "Convertibili selezionati (video/audio): {} - gli altri tipi vengono saltati.",
                    convertible.len()
                ));
                for preset in Preset::all() {
                    let chosen = !self.tools.use_imported && self.tools.preset == preset;
                    if ui
                        .radio(
                            chosen,
                            format!(
                                "{} (.{}) - {}",
                                preset.name(),
                                preset.extension(),
                                preset.description()
                            ),
                        )
                        .clicked()
                    {
                        self.tools.preset = preset;
                        self.tools.use_imported = false;
                    }
                }
                if let Some(imported) = &self.tools.imported_preset {
                    let label = format!(
                        "Preset importato: {} (.{}) - {}",
                        imported.name, imported.extension, imported.description
                    );
                    if ui.radio(self.tools.use_imported, label).clicked() {
                        self.tools.use_imported = true;
                    }
                    if self.tools.use_imported {
                        ui.colored_label(
                            egui::Color32::LIGHT_RED,
                            "Attenzione: un preset importato esegue i suoi argomenti \
                             FFmpeg in locale. Usalo solo se arriva da una fonte fidata.",
                        );
                        ui.monospace(format!("ffmpeg {}", imported.ffmpeg_args.join(" ")));
                        ui.checkbox(
                            &mut self.tools.imported_confirmed,
                            "Ho capito e mi fido di questo preset",
                        );
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    match &self.tools.dest_dir {
                        Some(dir) => ui.label(format!("Destinazione: {}", dir.display())),
                        None => ui.label("Destinazione: stessa cartella di ogni file"),
                    };
                    if ui.button("Scegli cartella destinazione...").clicked()
                        && let Some(dir) = rfd::FileDialog::new()
                            .set_title("Cartella destinazione conversione")
                            .pick_folder()
                    {
                        self.tools.dest_dir = Some(dir);
                    }
                    if self.tools.dest_dir.is_some() && ui.button("Usa cartella dei file").clicked()
                    {
                        self.tools.dest_dir = None;
                    }
                });
                if ui
                    .checkbox(
                        &mut self.tools.overwrite,
                        "Sovrascrivi gli output esistenti",
                    )
                    .changed()
                {
                    self.tools.confirm_overwrite = false;
                }
                let spec = self.tools.active_spec();
                let can_convert = !job.running && !convertible.is_empty() && spec.is_some();
                if self.tools.overwrite && !self.tools.confirm_overwrite {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        "La sovrascrittura sostituisce i file di destinazione esistenti \
                         (mai i file sorgente). Conferma per continuare.",
                    );
                    if ui
                        .add_enabled(can_convert, egui::Button::new("Confermo la sovrascrittura"))
                        .clicked()
                    {
                        self.tools.confirm_overwrite = true;
                    }
                } else if ui
                    .add_enabled(
                        can_convert,
                        egui::Button::new(format!("Converti {} file", convertible.len()))
                            .min_size(egui::vec2(170.0, 34.0)),
                    )
                    .clicked()
                    && let Some(spec) = spec
                {
                    let dest = self.tools.dest_dir.clone();
                    let overwrite = self.tools.overwrite;
                    self.tools.confirm_overwrite = false;
                    self.start_job("Conversione", convertible.len(), move |progress| {
                        suite::convert_batch(
                            &convertible,
                            &spec,
                            dest.as_deref(),
                            overwrite,
                            progress,
                        )
                    });
                }
                if self.tools.use_imported && !self.tools.imported_confirmed {
                    ui.small("Conferma la fiducia nel preset importato per convertire.");
                }

                ui.separator();
                ui.heading("3. MetaFix Social Clean");
                ui.label(format!(
                    "Ripulibili selezionati (video/audio/foto): {} - gli altri tipi vengono saltati.",
                    cleanable.len()
                ));
                ui.label(
                    "Rimuove GPS, numeri di serie e commenti dai file selezionati, \
                     conservando data, orientamento e spazio colore. Prima di \
                     modificare ogni file viene creata una copia di backup con \
                     suffisso .orig accanto all'originale; se la pulizia fallisce, \
                     l'originale viene ripristinato.",
                );
                if !self.tools.confirm_clean {
                    if ui
                        .add_enabled(
                            !job.running && !cleanable.is_empty(),
                            egui::Button::new(format!(
                                "Pulisci metadati di {} file...",
                                cleanable.len()
                            ))
                            .min_size(egui::vec2(220.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.tools.confirm_clean = true;
                    }
                } else {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        format!(
                            "Confermi la modifica di {} file? Verranno creati i backup .orig.",
                            cleanable.len()
                        ),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !job.running,
                                egui::Button::new("Si', pulisci con backup .orig"),
                            )
                            .clicked()
                        {
                            self.tools.confirm_clean = false;
                            self.start_job("Pulizia metadati", cleanable.len(), move |progress| {
                                suite::clean_batch(&cleanable, progress)
                            });
                        }
                        if ui.button("Annulla").clicked() {
                            self.tools.confirm_clean = false;
                        }
                    });
                }

                ui.separator();
                ui.heading("4. Preset e manifest JSON");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Esporta preset corrente...").clicked() {
                        let spec = if self.tools.use_imported {
                            self.tools.imported_preset.clone()
                        } else {
                            Some(self.tools.preset.spec())
                        };
                        if let Some(spec) = spec
                            && let Some(path) = rfd::FileDialog::new()
                                .set_title("Esporta preset JSON")
                                .set_file_name(format!("preset-{}.json", spec.name))
                                .add_filter("JSON", &["json"])
                                .save_file()
                        {
                            self.tools.status =
                                match suite::save_preset_file(&spec, &path, true) {
                                    Ok(()) => format!(
                                        "Preset '{}' esportato: {}",
                                        spec.name,
                                        path.display()
                                    ),
                                    Err(e) => format!("Export preset fallito: {e}"),
                                };
                        }
                    }
                    if ui.button("Importa preset JSON...").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title("Importa preset JSON (solo fonti fidate)")
                            .add_filter("JSON", &["json"])
                            .pick_file()
                    {
                        match suite::load_preset_file(&path) {
                            Ok(spec) => {
                                self.tools.status = format!(
                                    "Preset importato e validato: {} (.{}, {} argomenti FFmpeg). \
                                     Controlla gli argomenti qui sopra e conferma la fiducia prima di usarlo.",
                                    spec.name,
                                    spec.extension,
                                    spec.ffmpeg_args.len()
                                );
                                self.tools.imported_preset = Some(spec);
                                self.tools.use_imported = true;
                                self.tools.imported_confirmed = false;
                            }
                            Err(e) => {
                                self.tools.status = format!("Import preset fallito: {e}");
                            }
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Nome progetto manifest");
                    ui.text_edit_singleline(&mut self.tools.manifest_name);
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !selected.is_empty(),
                            egui::Button::new("Esporta manifest degli asset selezionati..."),
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title("Esporta manifest progetto JSON")
                            .set_file_name("manifest.json")
                            .add_filter("JSON", &["json"])
                            .save_file()
                    {
                        let root = self
                            .recent_folder
                            .as_deref()
                            .filter(|r| selected.iter().all(|a| a.path.starts_with(r)));
                        let project =
                            suite::manifest_from_assets(&self.tools.manifest_name, &selected, root);
                        match suite::save_manifest_file(&project, &path, true) {
                            Ok(()) => {
                                self.tools.status =
                                    format!("Manifest esportato: {}", path.display());
                                self.tools.report = suite::manifest_report(&project).lines();
                            }
                            Err(e) => {
                                self.tools.status = format!("Export manifest fallito: {e}");
                            }
                        }
                    }
                    if ui.button("Importa manifest JSON...").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title("Importa manifest progetto JSON")
                            .add_filter("JSON", &["json"])
                            .pick_file()
                    {
                        match suite::load_manifest_file(&path) {
                            Ok(project) => {
                                let mut lines = suite::manifest_report(&project).lines();
                                let base = path.parent().unwrap_or(Path::new("."));
                                let (found, missing) =
                                    suite::resolve_manifest_assets(&project, base);
                                lines.push(format!(
                                    "File trovati accanto al manifest: {} - mancanti: {}",
                                    found.len(),
                                    missing.len()
                                ));
                                lines.extend(missing.iter().map(|m| format!("  mancante: {m}")));
                                self.tools.report = lines;
                                if found.is_empty() {
                                    self.tools.status = format!(
                                        "Manifest valido '{}', ma nessun file trovato accanto al JSON: libreria invariata.",
                                        project.name
                                    );
                                } else {
                                    self.tools.status = format!(
                                        "Manifest '{}' importato: {} file caricati in Libreria.",
                                        project.name,
                                        found.len()
                                    );
                                    self.add_paths(ctx, &found, true);
                                }
                            }
                            Err(e) => {
                                self.tools.status = format!("Import manifest fallito: {e}");
                            }
                        }
                    }
                });
                ui.small(
                    "Il manifest registra gli asset con licenza da dichiarare: \
                     il report elenca le licenze mancanti finche' il campo spdx \
                     nel JSON non viene compilato.",
                );

                ui.separator();
                if job.running {
                    ui.add(egui::ProgressBar::new(job.progress).show_percentage());
                }
                if !job.message.is_empty() {
                    ui.label(&job.message);
                }
                if !self.tools.status.is_empty() {
                    ui.label(&self.tools.status);
                }
                let report_lines = if !job.report.is_empty() {
                    &job.report
                } else {
                    &self.tools.report
                };
                if !report_lines.is_empty() {
                    ui.heading("Report");
                    egui::ScrollArea::vertical()
                        .id_salt("tools-report")
                        .max_height(180.0)
                        .show(ui, |ui| {
                            for line in report_lines {
                                ui.monospace(line);
                            }
                        });
                }
            });
    }
}

impl AssetBrowser {
    /// Stato strumenti deterministico per lo screenshot CI: tutti gli
    /// asset selezionati, preset social, report manifest reale dal core.
    fn setup_tools_visual(&mut self) {
        self.tools.selected = self.assets.iter().map(|a| a.path.clone()).collect();
        self.tools.preset = Preset::SocialMp4;
        self.tools.use_imported = false;
        self.tools.manifest_name = "fixture".into();
        let project = suite::manifest_from_assets("fixture", &self.assets, None);
        self.tools.report = suite::manifest_report(&project).lines();
        self.tools.status = "Stato di prova: asset selezionati, preset social".into();
        self.view = View::Tools;
    }

    /// Stato editor deterministico per lo screenshot CI: 2 clip con
    /// trim dalla fixture, testo globale, audio separato, playhead a
    /// 1 s (frame verde), anteprima caricata subito dal core.
    fn setup_editor_visual(&mut self, ctx: &egui::Context) {
        let video = self
            .assets
            .iter()
            .find(|a| a.kind == core_project::AssetKind::Video)
            .map(|a| a.path.clone());
        let audio = self
            .assets
            .iter()
            .find(|a| a.kind == core_project::AssetKind::Audio)
            .map(|a| a.path.clone());
        let Some(video) = video else {
            eprintln!("visual-test: nessun video per l'editor");
            std::process::exit(2);
        };
        let info = core_media::editor::clip_info(&video).unwrap_or_else(|e| {
            eprintln!("visual-test: probe editor fallito: {e}");
            std::process::exit(2);
        });
        let project = &mut self.editor.project;
        project.clips.clear();
        project
            .add_clip(&video, info.duration_secs, info.has_audio)
            .expect("clip editor 1");
        project
            .add_clip(&video, info.duration_secs, info.has_audio)
            .expect("clip editor 2");
        project.set_trim(0, 0.5, 2.5).expect("trim clip 1");
        project.set_trim(1, 2.5, 4.5).expect("trim clip 2");
        project.global_text = Some(TextOverlay {
            text: "Ancora Media Suite".into(),
            position: TextPosition::Bottom,
            size_px: 72,
            color_hex: "FFFFFF".into(),
        });
        if let Some(audio) = audio
            && let Ok(audio_info) = core_media::editor::clip_info(&audio)
        {
            let _ = project.set_audio_track(&audio, audio_info.duration_secs);
        }
        self.editor.selected = 0;
        self.editor.playhead_secs = 1.0;
        self.editor.preview_override = None;
        self.editor.preview_key.clear();
        self.editor.status = "Timeline di prova: 2 clip con trim, testo e audio".into();
        self.view = View::Editor;
        self.editor.refresh_preview(ctx, true);
    }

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
        let (grid_done, hover_done, player_done, editor_done, tools_done, error) = {
            let g = shared.lock().expect("mutex visual test");
            (
                g.grid_done,
                g.hover_done,
                g.player_done,
                g.editor_done,
                g.tools_done,
                g.error.clone(),
            )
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
                    // Editor deterministico: 2 clip dalla fixture con
                    // trim, testo globale, traccia audio, anteprima
                    // frame reale, controlli export visibili.
                    self.setup_editor_visual(ctx);
                    let test = self.visual_test.as_mut().expect("visual test presente");
                    test.stage = VisualStage::EditorShot;
                    test.frames_in_stage = 0;
                } else if frames == VISUAL_SETTLE_FRAMES {
                    let path = out_dir.join("03-player.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(save_screenshot_png(
                        &shared, path, 2,
                    )));
                }
            }
            VisualStage::EditorShot => {
                if editor_done {
                    self.setup_tools_visual();
                    let test = self.visual_test.as_mut().expect("visual test presente");
                    test.stage = VisualStage::ToolsShot;
                    test.frames_in_stage = 0;
                } else if frames == VISUAL_SETTLE_FRAMES {
                    let path = out_dir.join("04-editor.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(save_screenshot_png(
                        &shared, path, 3,
                    )));
                }
            }
            VisualStage::ToolsShot => {
                if tools_done {
                    let test = self.visual_test.as_mut().expect("visual test presente");
                    test.stage = VisualStage::Done;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else if frames == VISUAL_SETTLE_FRAMES {
                    let path = out_dir.join("05-tools.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(save_screenshot_png(
                        &shared, path, 4,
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
        if !self.style_applied {
            self.style_applied = true;
            // Tema leggibile: pulsanti piu' grandi, spaziatura ariosa.
            // I colori restano quelli del tema egui (chiaro/scuro).
            ctx.global_style_mut(|style| {
                style.spacing.button_padding = egui::vec2(10.0, 6.0);
                style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            });
        }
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
                    .add(egui::Button::selectable(
                        self.view == View::Player,
                        "Player",
                    ))
                    .clicked()
                {
                    self.view = View::Player;
                }
                let editor_label = if self.editor.project.clips.is_empty() {
                    "Editor".to_string()
                } else {
                    format!("Editor ({})", self.editor.project.clips.len())
                };
                if ui
                    .add(egui::Button::selectable(
                        self.view == View::Editor,
                        editor_label,
                    ))
                    .clicked()
                {
                    self.view = View::Editor;
                }
                let tools_label = if self.tools.selected.is_empty() {
                    "Strumenti".to_string()
                } else {
                    format!("Strumenti ({})", self.tools.selected.len())
                };
                if ui
                    .add(egui::Button::selectable(
                        self.view == View::Tools,
                        tools_label,
                    ))
                    .clicked()
                {
                    self.view = View::Tools;
                }
                if ui.button("Aiuto").clicked() {
                    self.help_open = !self.help_open;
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
                    self.tools.selected.clear();
                    self.status = "Nessun asset caricato".into();
                }
            });
            if !self.current_label.is_empty() {
                ui.label(format!("Selezione: {}", self.current_label));
            }
            ui.label(&self.status);
        });
        egui::Panel::bottom("footer").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.small(&self.tools_line);
                ui.separator();
                ui.small(
                    "Libreria: doppio click riproduce, trascina file/cartelle per aggiungerli |                      Player: Spazio play/pausa, frecce +-5 s, M muto, F schermo intero, Esc indietro |                      Dettagli nel pulsante Aiuto",
                );
            });
        });
        if self.help_open {
            let mut open = true;
            egui::Window::new("Aiuto - Ancora Media Suite")
                .open(&mut open)
                .resizable(true)
                .default_width(520.0)
                .show(&ctx, |ui| {
                    ui.heading("Flusso di lavoro");
                    ui.label("1. Libreria: apri una cartella, aggiungi file sfusi o trascinali nella finestra.");
                    ui.label("2. Player: riproduci video/audio con playlist, seek, volume e velocita'.");
                    ui.label("3. Editor: aggiungi clip alla timeline, trim/split/testo/audio, esporta MP4 social.");
                    ui.label("4. Strumenti: converti in batch, pulisci i metadati (backup .orig), esporta/importa preset e manifest JSON.");
                    ui.separator();
                    ui.heading("Scorciatoie");
                    ui.label("Player: Spazio play/pausa | Frecce sinistra/destra -/+ 5 s | M muto | F schermo intero | Esc esci da schermo intero o torna alla Libreria.");
                    ui.label("Libreria: doppio click su video/audio apre il Player; su foto apre l'app predefinita; passaggio del mouse su un video mostra l'anteprima animata.");
                    ui.separator();
                    ui.heading("Limiti onesti");
                    ui.label("Sincronia audio/video del Player best-effort (lip-sync non garantito). Anteprima Editor frame-based, non riproduzione della composizione; niente transizioni o effetti. Conversione e pulizia richiedono i sidecar FFmpeg/ExifTool indicati nel footer.");
                });
            self.help_open = open;
        }
        let mut play_request: Option<usize> = None;
        let mut timeline_request: Option<usize> = None;
        let mut audio_request: Option<usize> = None;
        let mut tools_request: Option<usize> = None;
        egui::CentralPanel::default().show(ui, |ui| {
            if self.view == View::Player {
                self.show_player(ui, &ctx);
                return;
            }
            if self.view == View::Editor {
                self.show_editor(ui, &ctx);
                return;
            }
            if self.view == View::Tools {
                self.show_tools(ui, &ctx);
                return;
            }
            if dragging {
                ui.heading("Rilascia per aggiungere file o cartelle");
            }
            if self.assets.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(50.0);
                    ui.heading("Benvenuto in Ancora Media Suite");
                    ui.label("1. Carica i media: Apri cartella, Aggiungi file");
                    ui.label("   oppure trascina file e cartelle in questa finestra.");
                    ui.label("2. Riproduci nel Player, monta nell'Editor,");
                    ui.label("3. converti e pulisci i metadati in Strumenti.");
                    ui.add_space(8.0);
                    ui.label("Premi Aiuto in alto per scorciatoie e limiti.");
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
                                            kind_label(asset.kind).to_string(),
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
                                    "{} - {:.1} MB",
                                    kind_label(asset.kind),
                                    asset.size_bytes as f64 / 1_000_000.0
                                ));
                                if matches!(
                                    asset.kind,
                                    core_project::AssetKind::Video | core_project::AssetKind::Audio
                                ) {
                                    if ui.button("Riproduci").clicked() {
                                        play_request = Some(i);
                                    }
                                    if asset.kind == core_project::AssetKind::Video {
                                        if ui.button("Aggiungi a timeline").clicked() {
                                            timeline_request = Some(i);
                                        }
                                    } else if ui.button("Audio editor").clicked() {
                                        audio_request = Some(i);
                                    }
                                }
                                if ui.button("Strumenti").clicked() {
                                    tools_request = Some(i);
                                }
                                // Hover su tutta la scheda, non solo
                                // sulla miniatura: bersaglio piu' ampio
                                // per il mouse reale.
                                if ui.rect_contains_pointer(ui.min_rect()) {
                                    hovered_now = Some(i);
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
        if let Some(i) = timeline_request
            && let Some(asset) = self.assets.get(i)
        {
            let path = asset.path.clone();
            self.add_to_timeline(&path);
        }
        if let Some(i) = audio_request
            && let Some(asset) = self.assets.get(i)
        {
            let path = asset.path.clone();
            self.set_editor_audio(&path);
        }
        if let Some(i) = tools_request
            && let Some(asset) = self.assets.get(i)
        {
            // Azione contestuale: Strumenti con questo solo asset selezionato.
            self.tools.selected.clear();
            self.tools.selected.insert(asset.path.clone());
            self.tools.confirm_clean = false;
            self.tools.confirm_overwrite = false;
            self.view = View::Tools;
        }
    }
}

/// Argomenti supportati:
/// `--folder <dir>` apre la cartella all'avvio (scan automatica in test).
/// `--screenshot-dir <dir>` modalita' test visivo: cattura griglia,
/// hover, player, editor e strumenti (01..05) in <dir>, poi esce con
/// codice 0 (2 su errore/timeout).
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
