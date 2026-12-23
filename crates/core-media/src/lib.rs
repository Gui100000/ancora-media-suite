//! Core media headless. FFmpeg/ffprobe solo come sidecar esterni (processo
//! separato via CLI/JSON): nessuna libreria GPL/LGPL linkata nel core.

use std::path::Path;
use std::process::Command;

use serde::Deserialize;

pub mod convert;
pub mod editor;
pub mod metafix;
pub mod player;
pub mod preset;
pub mod scan;
pub mod suite;
pub mod thumb;
pub mod tools;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("strumento esterno non trovato: {0}")]
    ToolMissing(String),
    #[error("ffprobe fallito su {path}: {stderr}")]
    Probe { path: String, stderr: String },
    #[error("output ffprobe non valido: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("player: {0}")]
    Player(String),
    #[error("preset non valido: {0}")]
    InvalidPreset(String),
    #[error("editor: {0}")]
    Editor(String),
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProbeResult {
    pub format: Format,
    #[serde(default)]
    pub streams: Vec<Stream>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Format {
    pub format_name: String,
    pub duration: Option<String>,
    pub size: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Stream {
    pub codec_type: String,
    pub codec_name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub avg_frame_rate: Option<String>,
}

impl ProbeResult {
    pub fn duration_secs(&self) -> Option<f64> {
        self.format.duration.as_deref()?.parse().ok()
    }
    pub fn video_stream(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.codec_type == "video")
    }
}

/// Ispeziona un file media tramite ffprobe (sidecar). `ffprobe` risolvibile
/// da PATH o da percorso esplicito gestito dal Tool Manager.
pub fn probe(path: &Path) -> Result<ProbeResult, MediaError> {
    let out = Command::new(crate::tools::resolve(crate::tools::Tool::Ffprobe))
        .args([
            "-v",
            "error",
            "-show_format",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MediaError::ToolMissing("ffprobe".into())
            } else {
                MediaError::Io(e)
            }
        })?;
    if !out.status.success() {
        return Err(MediaError::Probe {
            path: path.display().to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ffprobe_json() {
        let raw = r#"{"format":{"format_name":"mov,mp4","duration":"12.500000","size":"12345"},
                      "streams":[{"codec_type":"video","codec_name":"h264","width":1920,"height":1080,"avg_frame_rate":"30/1"}]}"#;
        let p: ProbeResult = serde_json::from_str(raw).unwrap();
        assert_eq!(p.duration_secs(), Some(12.5));
        assert_eq!(p.video_stream().unwrap().width, Some(1920));
    }
}
