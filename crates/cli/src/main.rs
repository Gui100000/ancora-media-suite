use std::path::{Path, PathBuf};
use std::process::ExitCode;

use core_media::convert::convert_spec;
use core_media::preset::PresetSpec;
use core_project::{Asset, License, Project};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(msg) => {
            if !msg.is_empty() {
                println!("{msg}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("errore: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<String, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["inspect", file] => {
            let p = core_media::probe(Path::new(file)).map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&serde_json::json!({
                "format": p.format.format_name,
                "duration_secs": p.duration_secs(),
                "streams": p.streams.len(),
                "video": p.video_stream().map(|v| serde_json::json!({
                    "codec": v.codec_name, "width": v.width, "height": v.height
                })),
            }))
            .unwrap())
        }
        ["convert", file, preset] => {
            let spec = load_preset(preset)?;
            convert_spec(Path::new(file), &spec, None, false)
                .map(|o| format!("creato {}", o.display()))
                .map_err(|e| e.to_string())
        }
        ["clean", file] => core_media::metafix::social_clean(Path::new(file))
            .map(|b| format!("pulito, backup {}", b.display()))
            .map_err(|e| e.to_string()),
        ["scan", dir] => {
            let assets = core_media::scan::scan(Path::new(dir)).map_err(|e| e.to_string())?;
            let mut out = String::new();
            for asset in &assets {
                out.push_str(&format!(
                    "{:?}\t{}\t{}\n",
                    asset.kind,
                    asset.size_bytes,
                    asset.path.display()
                ));
            }
            out.push_str(&format!("totale: {} asset", assets.len()));
            Ok(out)
        }
        ["tools"] => {
            let mut out = String::new();
            for st in core_media::tools::detect_all(&core_media::tools::ToolConfig::default()) {
                match &st.version {
                    Some(v) => out.push_str(&format!("{}\tOK\t{v}\n", st.tool.name())),
                    None => out.push_str(&format!(
                        "{}\tMANCANTE\t{}\n",
                        st.tool.name(),
                        st.missing_hint()
                    )),
                }
            }
            Ok(out.trim_end().to_string())
        }
        ["thumb", file] => {
            let cache = std::env::temp_dir().join("ancora-media-suite-cache");
            core_media::thumb::hover_strip(Path::new(file), 320, &cache)
                .map(|strip| {
                    strip
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .map_err(|e| e.to_string())
        }
        ["preset", "list"] => Ok(PresetSpec::builtins()
            .iter()
            .map(|p| format!("{}\t.{}\t{}", p.name, p.extension, p.description))
            .collect::<Vec<_>>()
            .join("\n")),
        ["preset", "export", name, out] => {
            let spec = PresetSpec::builtin(name).ok_or_else(|| {
                format!("preset integrato sconosciuto: {name} (vedi preset list)")
            })?;
            write_new(Path::new(out), &spec.to_json().map_err(|e| e.to_string())?)?;
            Ok(format!("preset {} esportato in {out}", spec.name))
        }
        ["preset", "import", file] => {
            let spec = load_preset(file)?;
            Ok(format!(
                "preset valido: {} (.{}, {} argomenti ffmpeg)",
                spec.name,
                spec.extension,
                spec.ffmpeg_args.len()
            ))
        }
        ["manifest", "export", dir, out] => manifest_export(Path::new(dir), Path::new(out)),
        ["manifest", "import", file] => {
            let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
            let project = Project::from_json(&text).map_err(|e| e.to_string())?;
            Ok(format!(
                "manifest valido: {} (schema {}, {} asset, {} senza licenza)",
                project.name,
                project.schema_version,
                project.assets.len(),
                project.unlicensed_assets().len()
            ))
        }
        _ => Err(
            "uso: ancora-cli inspect <file> | convert <file> <remux|av1|social|preset.json> | \
             clean <file> | scan <dir> | tools | thumb <file> | \
             preset list|export <nome> <file.json>|import <file.json> | \
             manifest export <dir> <file.json>|import <file.json>"
                .to_string(),
        ),
    }
}

/// Preset integrato per nome, oppure file JSON esportato in precedenza.
fn load_preset(name_or_file: &str) -> Result<PresetSpec, String> {
    if let Some(spec) = PresetSpec::builtin(name_or_file) {
        return Ok(spec);
    }
    let text = std::fs::read_to_string(name_or_file)
        .map_err(|_| format!("preset sconosciuto: {name_or_file} (nome integrato o file .json)"))?;
    PresetSpec::from_json(&text).map_err(|e| e.to_string())
}

/// Scrive senza sovrascrivere un file esistente.
fn write_new(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
    f.write_all(b"\n").map_err(|e| e.to_string())
}

/// Manifest da scansione cartella: path relativi alla radice, licenze da
/// compilare (spdx vuoto = bloccato dal pre-flight finche' non dichiarata).
fn manifest_export(dir: &Path, out: &Path) -> Result<String, String> {
    let assets = core_media::scan::scan(dir).map_err(|e| e.to_string())?;
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "progetto".to_string());
    let mut project = Project::new(name);
    for (i, asset) in assets.iter().enumerate() {
        let rel: PathBuf = asset
            .path
            .strip_prefix(dir)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| asset.path.clone());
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
    let json = project.to_json().map_err(|e| e.to_string())?;
    write_new(out, &json)?;
    Ok(format!(
        "manifest esportato in {} ({} asset, licenze da dichiarare)",
        out.display(),
        project.assets.len()
    ))
}
