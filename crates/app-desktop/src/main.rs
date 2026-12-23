//! Asset browser desktop (egui/eframe). Zero logica di business: scan,
//! thumbnail e stato strumenti arrivano da core-media.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use core_media::scan::ScannedAsset;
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

struct AssetBrowser {
    folder: String,
    assets: Vec<ScannedAsset>,
    textures: Vec<Option<egui::TextureHandle>>,
    /// Frame hover-strip per indice asset, caricati pigramente dal core.
    hover_textures: HashMap<usize, Vec<egui::TextureHandle>>,
    hovered: Option<usize>,
    hover_started_at: f64,
    status: String,
    tools_line: String,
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
            status: "Scegli una cartella e premi Scansiona".into(),
            tools_line,
        }
    }
}

impl AssetBrowser {
    fn scan(&mut self, ctx: &egui::Context) {
        let root = PathBuf::from(self.folder.trim());
        match core_media::scan::scan(&root) {
            Ok(assets) => {
                self.status = format!("{} asset in {}", assets.len(), root.display());
                self.textures = assets.iter().map(|a| load_thumbnail(ctx, a)).collect();
                self.hover_textures.clear();
                self.hovered = None;
                self.assets = assets;
            }
            Err(e) => {
                self.status = format!("Errore scansione: {e}");
                self.assets.clear();
                self.textures.clear();
                self.hover_textures.clear();
                self.hovered = None;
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
        self.ensure_hover_strip(&ctx);
        let now = ctx.input(|i| i.time);
        if self.hovered.is_some() {
            // Animazione hover: repaint a cadenza frame, non a vuoto.
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        egui::Panel::top("bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Cartella:");
                ui.text_edit_singleline(&mut self.folder);
                if ui.button("Scansiona").clicked() {
                    self.scan(&ctx);
                }
            });
            ui.label(&self.status);
            ui.label(&self.tools_line);
        });
        egui::CentralPanel::default().show(ui, |ui| {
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
                                        frames.get(hover_frame_index(
                                            now - self.hover_started_at,
                                            frames.len(),
                                        ))
                                    })
                                } else {
                                    None
                                };
                                let tex = hover_tex
                                    .or_else(|| self.textures.get(i).and_then(|t| t.as_ref()));
                                let response = match tex {
                                    Some(tex) => ui.image((tex.id(), egui::vec2(168.0, 95.0))),
                                    None => ui.allocate_response(
                                        egui::vec2(168.0, 95.0),
                                        egui::Sense::hover(),
                                    ),
                                };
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
                            });
                            if (i + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                        if hovered_now != self.hovered {
                            self.hovered = hovered_now;
                            self.hover_started_at = now;
                        }
                    });
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Ancora Media Suite",
        options,
        Box::new(|_cc| Ok(Box::<AssetBrowser>::default())),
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
