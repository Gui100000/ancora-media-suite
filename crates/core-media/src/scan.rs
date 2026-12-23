//! Asset browser: scansione ricorsiva locale con classificazione per tipo.
//! Nessun accesso rete, nessuna dipendenza desktop: pronto per Android.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use core_project::AssetKind;

#[derive(Debug, Clone, PartialEq)]
pub struct ScannedAsset {
    pub path: PathBuf,
    pub kind: AssetKind,
    pub size_bytes: u64,
}

pub fn classify(path: &Path) -> Option<AssetKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v" => AssetKind::Video,
        "mp3" | "wav" | "flac" | "opus" | "m4a" | "aac" | "ogg" => AssetKind::Audio,
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif" | "tif" | "tiff" => AssetKind::Image,
        "srt" | "vtt" | "ass" => AssetKind::Subtitle,
        _ => return None,
    })
}

/// Scansione ricorsiva; salta directory nascoste e symlink a directory.
pub fn scan(root: &Path) -> std::io::Result<Vec<ScannedAsset>> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let ft = entry.file_type()?;
            if ft.is_dir() {
                let hidden = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with('.'))
                    .unwrap_or(false);
                if !hidden {
                    stack.push(path);
                }
            } else if ft.is_file()
                && let Some(kind) = classify(&path)
            {
                out.push(ScannedAsset {
                    size_bytes: entry.metadata().map(|m| m.len()).unwrap_or(0),
                    path,
                    kind,
                });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Espande percorsi misti (cartelle e file sfusi) in asset classificati,
/// deduplicati per percorso canonico quando possibile. Percorsi non
/// supportati o inesistenti sono ignorati e conteggiati nel secondo valore.
pub fn assets_from_paths(paths: &[PathBuf]) -> (Vec<ScannedAsset>, usize) {
    let mut out: Vec<ScannedAsset> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut ignored = 0usize;
    let mut push = |asset: ScannedAsset, out: &mut Vec<ScannedAsset>| {
        let key = std::fs::canonicalize(&asset.path).unwrap_or_else(|_| asset.path.clone());
        if seen.insert(key) {
            out.push(asset);
        }
    };
    for path in paths {
        if path.is_dir() {
            match scan(path) {
                Ok(assets) => {
                    for a in assets {
                        push(a, &mut out);
                    }
                }
                Err(_) => ignored += 1,
            }
        } else if path.is_file() {
            match classify(path) {
                Some(kind) => push(
                    ScannedAsset {
                        size_bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
                        path: path.clone(),
                        kind,
                    },
                    &mut out,
                ),
                None => ignored += 1,
            }
        } else {
            ignored += 1;
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    (out, ignored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_estensioni() {
        assert_eq!(classify(Path::new("a.MP4")), Some(AssetKind::Video));
        assert_eq!(classify(Path::new("a.flac")), Some(AssetKind::Audio));
        assert_eq!(classify(Path::new("a.txt")), None);
    }

    #[test]
    fn file_sfusi_e_deduplica() {
        let dir = std::env::temp_dir().join(format!("ancora-scan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.mp4"), b"x").unwrap();
        std::fs::write(dir.join("sub/b.JPG"), b"yy").unwrap();
        std::fs::write(dir.join("note.txt"), b"z").unwrap();
        // Cartella + stesso file sfuso + file non supportato + inesistente.
        let (assets, ignored) = assets_from_paths(&[
            dir.clone(),
            dir.join("a.mp4"),
            dir.join("note.txt"),
            dir.join("manca.mp4"),
        ]);
        assert_eq!(assets.len(), 2);
        assert_eq!(ignored, 2);
        assert_eq!(assets[0].kind, AssetKind::Video);
        assert_eq!(assets[1].kind, AssetKind::Image);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
