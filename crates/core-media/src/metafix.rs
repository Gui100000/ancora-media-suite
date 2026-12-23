//! MetaFix & Social Clean: rimozione GPS e metadati sensibili via ExifTool
//! sidecar, sempre con backup dell'originale.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::MediaError;

/// Copia di backup con suffisso `.orig` accanto al file.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".orig");
    PathBuf::from(s)
}

/// Rimuove GPS, seriali e commenti; conserva data/orientamento e spazio
/// colore. Crea backup prima di modificare.
pub fn social_clean(path: &Path) -> Result<PathBuf, MediaError> {
    let backup = backup_path(path);
    std::fs::copy(path, &backup)?;
    let res = Command::new(crate::tools::resolve(crate::tools::Tool::Exiftool))
        .args([
            "-overwrite_original",
            "-GPS*=",
            "-SerialNumber=",
            "-CameraSerialNumber=",
            "-LensSerialNumber=",
            "-Comment=",
            "-XPComment=",
            "-UserComment=",
        ])
        .arg(path)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MediaError::ToolMissing("exiftool".into())
            } else {
                MediaError::Io(e)
            }
        })?;
    if !res.status.success() {
        // Ripristina l'originale: mai lasciare un file a meta' pulizia.
        let _ = std::fs::copy(&backup, path);
        return Err(MediaError::Probe {
            path: path.display().to_string(),
            stderr: String::from_utf8_lossy(&res.stderr).trim().to_string(),
        });
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_naming() {
        assert_eq!(
            backup_path(Path::new("/m/a.mp4")),
            PathBuf::from("/m/a.mp4.orig")
        );
    }
}
