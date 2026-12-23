//! Thumbnail e hover-strip: frame estratti via FFmpeg sidecar a istanti
//! percentuali della durata, con cache su disco indicizzata da
//! hash(percorso canonico + mtime + dimensione + istante + larghezza).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{MediaError, probe};

/// Istanti percentuali di default per l'hover-preview stile Eagle.
pub const HOVER_PERCENTS: [f64; 5] = [0.05, 0.25, 0.5, 0.75, 0.95];

pub fn cache_key(path: &Path, percent: f64, width: u32) -> std::io::Result<String> {
    let meta = std::fs::metadata(path)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut h = DefaultHasher::new();
    canonical.hash(&mut h);
    mtime.hash(&mut h);
    meta.len().hash(&mut h);
    ((percent * 1000.0) as u64).hash(&mut h);
    width.hash(&mut h);
    Ok(format!("{:016x}", h.finish()))
}

pub fn cache_path(cache_dir: &Path, key: &str) -> PathBuf {
    cache_dir.join(format!("{key}.jpg"))
}

/// Estrae un frame all'istante percentuale (0.0..=1.0), larghezza `width`
/// (altezza proporzionale). Usa la cache se presente.
pub fn thumbnail(
    path: &Path,
    percent: f64,
    width: u32,
    cache_dir: &Path,
) -> Result<PathBuf, MediaError> {
    let percent = percent.clamp(0.0, 0.999);
    let key = cache_key(path, percent, width)?;
    let out = cache_path(cache_dir, &key);
    if out.is_file() {
        return Ok(out);
    }
    let duration = probe(path)?.duration_secs().unwrap_or(0.0);
    let at = (duration * percent).max(0.0);
    std::fs::create_dir_all(cache_dir)?;
    let res = Command::new(crate::tools::resolve(crate::tools::Tool::Ffmpeg))
        .args(["-v", "error", "-ss", &format!("{at:.3}"), "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={width}:-2"),
            "-q:v",
            "3",
            "-y",
        ])
        .arg(&out)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MediaError::ToolMissing("ffmpeg".into())
            } else {
                MediaError::Io(e)
            }
        })?;
    if !res.status.success() || !out.is_file() {
        return Err(MediaError::Probe {
            path: path.display().to_string(),
            stderr: String::from_utf8_lossy(&res.stderr).trim().to_string(),
        });
    }
    Ok(out)
}

/// Hover-strip completa: un frame per istante percentuale di default.
pub fn hover_strip(path: &Path, width: u32, cache_dir: &Path) -> Result<Vec<PathBuf>, MediaError> {
    HOVER_PERCENTS
        .iter()
        .map(|p| thumbnail(path, *p, width, cache_dir))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chiave_stabile_e_sensibile() {
        let dir = std::env::temp_dir().join("ancora-thumb-test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("clip.mp4");
        std::fs::write(&f, b"fake").unwrap();
        let k1 = cache_key(&f, 0.5, 320).unwrap();
        assert_eq!(k1, cache_key(&f, 0.5, 320).unwrap());
        assert_ne!(k1, cache_key(&f, 0.25, 320).unwrap());
        assert_ne!(k1, cache_key(&f, 0.5, 640).unwrap());
    }
}
