//! Convertitore batch: remux lossless o ricodifica con preset royalty-free
//! (AV1/Opus) o compatibilita' social (H.264/AAC). Solo sidecar FFmpeg.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::MediaError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Copia stream senza ricodifica, cambio contenitore.
    Remux,
    /// AV1 + Opus in WebM, royalty-free.
    Av1Opus,
    /// H.264 + AAC in MP4, massima compatibilita' social.
    SocialMp4,
}

impl Preset {
    pub fn extension(self) -> &'static str {
        match self {
            Preset::Remux => "mkv",
            Preset::Av1Opus => "webm",
            Preset::SocialMp4 => "mp4",
        }
    }

    pub fn ffmpeg_args(self) -> Vec<&'static str> {
        match self {
            Preset::Remux => vec!["-c", "copy"],
            Preset::Av1Opus => vec![
                "-c:v",
                "libsvtav1",
                "-crf",
                "30",
                "-preset",
                "8",
                "-c:a",
                "libopus",
                "-b:a",
                "128k",
            ],
            Preset::SocialMp4 => vec![
                "-c:v",
                "libx264",
                "-crf",
                "18",
                "-preset",
                "medium",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
            ],
        }
    }
}

pub fn output_path(input: &Path, preset: Preset, out_dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default();
    let dir = out_dir.map(Path::to_path_buf).unwrap_or_else(|| {
        input
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    });
    dir.join(stem).with_extension(preset.extension())
}

/// Converte un file. Non sovrascrive mai l'input; rifiuta output esistente
/// salvo `overwrite`.
pub fn convert(
    input: &Path,
    preset: Preset,
    out_dir: Option<&Path>,
    overwrite: bool,
) -> Result<PathBuf, MediaError> {
    let out = output_path(input, preset, out_dir);
    if out == input {
        return Err(MediaError::Probe {
            path: input.display().to_string(),
            stderr: "output coincide con input".into(),
        });
    }
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-i"])
        .arg(input)
        .args(preset.ffmpeg_args());
    cmd.arg(if overwrite { "-y" } else { "-n" }).arg(&out);
    let res = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            MediaError::ToolMissing("ffmpeg".into())
        } else {
            MediaError::Io(e)
        }
    })?;
    if !res.status.success() {
        return Err(MediaError::Probe {
            path: input.display().to_string(),
            stderr: String::from_utf8_lossy(&res.stderr).trim().to_string(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_args_e_output() {
        assert!(Preset::Remux.ffmpeg_args().contains(&"copy"));
        assert!(Preset::Av1Opus.ffmpeg_args().contains(&"libsvtav1"));
        let out = output_path(Path::new("/media/clip.mov"), Preset::SocialMp4, None);
        assert_eq!(out, PathBuf::from("/media/clip.mp4"));
    }
}
