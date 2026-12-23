//! Integrazione suite (Stadio 3): operazioni batch e scambio JSON
//! preset/manifest usate da GUI Strumenti e CLI. Tutta la logica sta
//! qui nel core headless; la UI presenta selezione, conferme e report.
//! FFmpeg/ExifTool restano sidecar esterni, mai linkati.

use std::io::Write;
use std::path::{Path, PathBuf};

use core_project::{Asset, AssetKind, License, Project};

use crate::MediaError;
use crate::convert::convert_spec;
use crate::preset::PresetSpec;
use crate::scan::ScannedAsset;

/// Esito di un singolo file in un'operazione batch: un errore su un
/// file non interrompe gli altri, viene riportato per-file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchItem {
    pub input: PathBuf,
    /// Output creato (conversione) o backup `.orig` (pulizia).
    pub output: Option<PathBuf>,
    pub error: Option<String>,
}

impl BatchItem {
    fn ok(input: &Path, output: PathBuf) -> Self {
        Self {
            input: input.to_path_buf(),
            output: Some(output),
            error: None,
        }
    }

    fn err(input: &Path, error: String) -> Self {
        Self {
            input: input.to_path_buf(),
            output: None,
            error: Some(error),
        }
    }

    /// Riga umana per il report UI/CLI.
    pub fn line(&self) -> String {
        let name = file_name(&self.input);
        match (&self.output, &self.error) {
            (Some(out), _) => format!("OK {name} -> {}", out.display()),
            (None, Some(e)) => format!("ERRORE {name}: {e}"),
            (None, None) => format!("SALTATO {name}"),
        }
    }
}

/// Report completo di un batch, con conteggi per lo stato umano.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchReport {
    pub items: Vec<BatchItem>,
}

impl BatchReport {
    pub fn ok_count(&self) -> usize {
        self.items.iter().filter(|i| i.error.is_none()).count()
    }

    pub fn err_count(&self) -> usize {
        self.items.iter().filter(|i| i.error.is_some()).count()
    }

    /// Riepilogo in una riga, es. "Conversione: 3 riusciti, 1 errore su 4".
    pub fn summary(&self, action: &str) -> String {
        format!(
            "{action}: {} riusciti, {} errori su {} file",
            self.ok_count(),
            self.err_count(),
            self.items.len()
        )
    }

    pub fn lines(&self) -> Vec<String> {
        self.items.iter().map(BatchItem::line).collect()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Conversione batch con preset integrato o importato. `progress`
/// riceve (fatti, totale, nome file corrente) prima di ogni file e
/// (totale, totale, "") alla fine. Senza `overwrite` un output
/// esistente e' un errore per-file, mai sovrascritto in silenzio;
/// l'input non viene mai sovrascritto (garanzia di `convert_spec`).
pub fn convert_batch(
    inputs: &[PathBuf],
    spec: &PresetSpec,
    out_dir: Option<&Path>,
    overwrite: bool,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> BatchReport {
    let mut items = Vec::with_capacity(inputs.len());
    for (i, input) in inputs.iter().enumerate() {
        progress(i, inputs.len(), &file_name(input));
        items.push(match convert_spec(input, spec, out_dir, overwrite) {
            Ok(out) => BatchItem::ok(input, out),
            Err(e) => BatchItem::err(input, e.to_string()),
        });
    }
    progress(inputs.len(), inputs.len(), "");
    BatchReport { items }
}

/// Pulizia metadati batch (MetaFix Social Clean): ogni file viene
/// copiato in backup `.orig` prima della modifica dal core; su errore
/// l'originale viene ripristinato (garanzia di `social_clean`).
pub fn clean_batch(
    inputs: &[PathBuf],
    progress: &mut dyn FnMut(usize, usize, &str),
) -> BatchReport {
    let mut items = Vec::with_capacity(inputs.len());
    for (i, input) in inputs.iter().enumerate() {
        progress(i, inputs.len(), &file_name(input));
        items.push(match crate::metafix::social_clean(input) {
            Ok(backup) => BatchItem::ok(input, backup),
            Err(e) => BatchItem::err(input, e.to_string()),
        });
    }
    progress(inputs.len(), inputs.len(), "");
    BatchReport { items }
}

/// Scrive testo JSON su file. Senza `overwrite` rifiuta un file
/// esistente (CLI); con `overwrite` la conferma e' gia' avvenuta nel
/// dialog nativo di salvataggio (GUI).
pub fn write_text_file(path: &Path, content: &str, overwrite: bool) -> Result<(), MediaError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    if overwrite {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let mut file = options.open(path)?;
    file.write_all(content.as_bytes())?;
    if !content.ends_with('\n') {
        file.write_all(b"\n")?;
    }
    Ok(())
}

/// Esporta un preset (integrato o importato) come JSON validato.
pub fn save_preset_file(spec: &PresetSpec, path: &Path, overwrite: bool) -> Result<(), MediaError> {
    write_text_file(path, &spec.to_json()?, overwrite)
}

/// Importa e valida un preset JSON. Un preset importato equivale a
/// codice: i suoi argomenti FFmpeg vengono eseguiti localmente in
/// conversione. Solo fonti fidate (avviso mostrato dalla UI/CLI).
pub fn load_preset_file(path: &Path) -> Result<PresetSpec, MediaError> {
    let text = std::fs::read_to_string(path)?;
    PresetSpec::from_json(&text)
}

/// Costruisce il manifest progetto dagli asset correnti. Percorsi
/// relativi a `root` quando possibile (manifest portabile), altrimenti
/// percorso completo come registrato. Licenze vuote da dichiarare:
/// compaiono nel report finche' `spdx` non viene compilato.
pub fn manifest_from_assets(name: &str, assets: &[ScannedAsset], root: Option<&Path>) -> Project {
    let mut project = Project::new(name);
    for (i, asset) in assets.iter().enumerate() {
        let rel = root
            .and_then(|r| asset.path.strip_prefix(r).ok())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| asset.path.clone());
        project.assets.push(Asset {
            id: format!("asset-{:04}", i + 1),
            path: rel.to_string_lossy().replace('\\', "/"),
            kind: asset.kind,
            license: License {
                spdx: String::new(),
                attribution: None,
                source_url: None,
            },
        });
    }
    project
}

/// Esporta il manifest JSON validato.
pub fn save_manifest_file(
    project: &Project,
    path: &Path,
    overwrite: bool,
) -> Result<(), MediaError> {
    let json = project
        .to_json()
        .map_err(|e| MediaError::Editor(e.to_string()))?;
    write_text_file(path, &json, overwrite)
}

/// Importa e valida un manifest JSON (schema, id univoci).
pub fn load_manifest_file(path: &Path) -> Result<Project, MediaError> {
    let text = std::fs::read_to_string(path)?;
    Project::from_json(&text).map_err(|e| MediaError::Editor(e.to_string()))
}

/// Report umano di un manifest: conteggi e licenze mancanti esplicite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestReport {
    pub name: String,
    pub schema_version: u32,
    pub total: usize,
    /// Percorsi degli asset senza licenza dichiarata (`spdx` vuoto).
    pub unlicensed: Vec<String>,
}

impl ManifestReport {
    pub fn summary(&self) -> String {
        format!(
            "Manifest '{}' (schema {}): {} asset, {} senza licenza dichiarata",
            self.name,
            self.schema_version,
            self.total,
            self.unlicensed.len()
        )
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![self.summary()];
        if self.unlicensed.is_empty() {
            lines.push("Tutte le licenze sono dichiarate.".into());
        } else {
            lines.push(
                "Licenze mancanti (compila il campo spdx nel JSON prima di pubblicare):".into(),
            );
            lines.extend(self.unlicensed.iter().map(|p| format!("  - {p}")));
        }
        lines
    }
}

pub fn manifest_report(project: &Project) -> ManifestReport {
    ManifestReport {
        name: project.name.clone(),
        schema_version: project.schema_version,
        total: project.assets.len(),
        unlicensed: project
            .unlicensed_assets()
            .iter()
            .map(|a| a.path.clone())
            .collect(),
    }
}

/// Risolve gli asset di un manifest rispetto alla cartella del file
/// JSON: restituisce (percorsi esistenti, percorsi mancanti). I
/// percorsi assoluti nel manifest vengono usati come sono.
pub fn resolve_manifest_assets(
    project: &Project,
    manifest_dir: &Path,
) -> (Vec<PathBuf>, Vec<String>) {
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for asset in &project.assets {
        let raw = PathBuf::from(&asset.path);
        let candidate = if raw.is_absolute() {
            raw
        } else {
            manifest_dir.join(raw)
        };
        if candidate.is_file() {
            found.push(candidate);
        } else {
            missing.push(asset.path.clone());
        }
    }
    (found, missing)
}

/// Tipi convertibili con FFmpeg (video/audio) e ripulibili con
/// ExifTool (video/audio/immagini): la UI li usa per dichiarare in
/// anticipo cosa verra' saltato, il core resta l'autorita' sugli esiti.
pub fn is_convertible(kind: AssetKind) -> bool {
    matches!(kind, AssetKind::Video | AssetKind::Audio)
}

pub fn is_cleanable(kind: AssetKind) -> bool {
    matches!(kind, AssetKind::Video | AssetKind::Audio | AssetKind::Image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(path: &str, kind: AssetKind) -> ScannedAsset {
        ScannedAsset {
            path: PathBuf::from(path),
            kind,
            size_bytes: 1,
        }
    }

    #[test]
    fn manifest_percorsi_relativi_e_report_licenze() {
        let assets = vec![
            asset("/media/progetto/clip.mp4", AssetKind::Video),
            asset("/altrove/foto.jpg", AssetKind::Image),
        ];
        let project = manifest_from_assets("demo", &assets, Some(Path::new("/media/progetto")));
        assert_eq!(project.assets[0].path, "clip.mp4");
        assert_eq!(project.assets[1].path, "/altrove/foto.jpg");
        let report = manifest_report(&project);
        assert_eq!(report.total, 2);
        assert_eq!(report.unlicensed.len(), 2);
        assert!(report.summary().contains("2 senza licenza"));
        assert_eq!(report.lines().len(), 4);
        // Roundtrip JSON completo.
        let back = Project::from_json(&project.to_json().unwrap()).unwrap();
        assert_eq!(back, project);
    }

    #[test]
    fn batch_errori_per_file_non_interrompono() {
        // Input inesistenti: ffmpeg manca o fallisce, ma ogni file ha
        // il suo esito e il progresso arriva fino in fondo.
        let inputs = vec![
            PathBuf::from("/non/esiste/a.mp4"),
            PathBuf::from("/non/esiste/b.mp4"),
        ];
        let spec = PresetSpec::builtin("remux").unwrap();
        let mut seen = Vec::new();
        let report = convert_batch(&inputs, &spec, None, false, &mut |done, total, _| {
            seen.push((done, total));
        });
        assert_eq!(report.items.len(), 2);
        assert_eq!(report.err_count(), 2);
        assert_eq!(seen.last(), Some(&(2, 2)));
        assert!(
            report
                .summary("Conversione")
                .contains("0 riusciti, 2 errori")
        );
        assert!(report.lines()[0].starts_with("ERRORE a.mp4"));
    }

    #[test]
    fn scrittura_json_senza_sovrascrittura() {
        let dir = std::env::temp_dir().join(format!("ancora-suite-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("preset.json");
        let spec = PresetSpec::builtin("social").unwrap();
        save_preset_file(&spec, &file, false).unwrap();
        // Seconda scrittura senza conferma: rifiutata.
        assert!(save_preset_file(&spec, &file, false).is_err());
        // Con conferma esplicita (dialog GUI): consentita.
        save_preset_file(&spec, &file, true).unwrap();
        assert_eq!(load_preset_file(&file).unwrap(), spec);

        let project = manifest_from_assets("demo", &[asset("clip.mp4", AssetKind::Video)], None);
        let manifest = dir.join("manifest.json");
        save_manifest_file(&project, &manifest, false).unwrap();
        let loaded = load_manifest_file(&manifest).unwrap();
        assert_eq!(loaded, project);
        // Asset relativo mancante: dichiarato, non inventato.
        let (found, missing) = resolve_manifest_assets(&loaded, &dir);
        assert!(found.is_empty());
        assert_eq!(missing, vec!["clip.mp4".to_string()]);
        std::fs::write(dir.join("clip.mp4"), b"x").unwrap();
        let (found, missing) = resolve_manifest_assets(&loaded, &dir);
        assert_eq!(found.len(), 1);
        assert!(missing.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tipi_convertibili_e_ripulibili() {
        assert!(is_convertible(AssetKind::Video));
        assert!(is_convertible(AssetKind::Audio));
        assert!(!is_convertible(AssetKind::Image));
        assert!(is_cleanable(AssetKind::Image));
        assert!(!is_cleanable(AssetKind::Subtitle));
    }
}
