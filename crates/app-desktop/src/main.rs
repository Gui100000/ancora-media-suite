//! Asset browser desktop (egui/eframe). Zero logica di business: scan,
//! thumbnail e stato strumenti arrivano da core-media.

use std::path::PathBuf;

use core_media::scan::ScannedAsset;
use eframe::egui;

struct AssetBrowser {
    folder: String,
    assets: Vec<ScannedAsset>,
    textures: Vec<Option<egui::TextureHandle>>,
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
                self.assets = assets;
            }
            Err(e) => {
                self.status = format!("Errore scansione: {e}");
                self.assets.clear();
                self.textures.clear();
            }
        }
    }
}

/// Thumbnail dal core (cache su disco) decodificata in texture egui.
/// Solo video per ora; gli altri tipi mostrano una scheda testuale.
fn load_thumbnail(ctx: &egui::Context, asset: &ScannedAsset) -> Option<egui::TextureHandle> {
    if asset.kind != core_project::AssetKind::Video {
        return None;
    }
    let cache = std::env::temp_dir().join("ancora-media-suite-cache");
    let thumb = core_media::thumb::thumbnail(&asset.path, 0.5, 320, &cache).ok()?;
    let img = image::open(&thumb).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(
        asset.path.display().to_string(),
        color,
        egui::TextureOptions::LINEAR,
    ))
}

impl eframe::App for AssetBrowser {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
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
                        for (i, asset) in self.assets.iter().enumerate() {
                            ui.vertical(|ui| {
                                ui.set_width(168.0);
                                match self.textures.get(i).and_then(|t| t.as_ref()) {
                                    Some(tex) => {
                                        ui.image((tex.id(), egui::vec2(168.0, 95.0)));
                                    }
                                    None => {
                                        ui.allocate_space(egui::vec2(168.0, 95.0));
                                    }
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
