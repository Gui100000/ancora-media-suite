//! Convertitore batch: remux lossless o ricodifica con preset royalty-free
//! (AV1/Opus) o compatibilita' social (H.264/AAC). Solo sidecar FFmpeg.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::MediaError;
use crate::preset::PresetSpec;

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
    pub fn all() -> [Preset; 3] {
        [Preset::Remux, Preset::Av1Opus, Preset::SocialMp4]
    }

    pub fn name(self) -> &'static str {
        match self {
            Preset::Remux => "remux",
            Preset::Av1Opus => "av1",
            Preset::SocialMp4 => "social",
        }
    }

    pub fn from_name(name: &str) -> Option<Preset> {
        Preset::all().into_iter().find(|p| p.name() == name)
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::Remux => "Copia stream senza ricodifica, cambio contenitore MKV",
            Preset::Av1Opus => "AV1 + Opus in WebM, royalty-free",
            Preset::SocialMp4 => "H.264 + AAC in MP4, massima compatibilita' social",
        }
    }

    /// Forma esportabile JSON del preset integrato.
    pub fn spec(self) -> PresetSpec {
        PresetSpec {
            schema_version: crate::preset::PRESET_SCHEMA_VERSION,
            name: self.name().to_string(),
            description: self.description().to_string(),
            extension: self.extension().to_string(),
            ffmpeg_args: self.ffmpeg_args().iter().map(|a| a.to_string()).collect(),
        }
    }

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
    output_path_for(input, preset.extension(), out_dir)
}

pub fn output_path_for(input: &Path, extension: &str, out_dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default();
    let dir = out_dir.map(Path::to_path_buf).unwrap_or_else(|| {
        input
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    });
    dir.join(stem).with_extension(extension)
}

/// Converte un file. Non sovrascrive mai l'input; rifiuta output esistente
/// salvo `overwrite`.
pub fn convert(
    input: &Path,
    preset: Preset,
    out_dir: Option<&Path>,
    overwrite: bool,
) -> Result<PathBuf, MediaError> {
    convert_spec(input, &preset.spec(), out_dir, overwrite)
}

/// Converte con un preset esportabile (integrato o importato da JSON).
/// Non sovrascrive mai l'input; rifiuta output esistente salvo `overwrite`.
pub fn convert_spec(
    input: &Path,
    spec: &PresetSpec,
    out_dir: Option<&Path>,
    overwrite: bool,
) -> Result<PathBuf, MediaError> {
    spec.validate()?;
    let out = output_path_for(input, &spec.extension, out_dir);
    if out == input {
        return Err(MediaError::Probe {
            path: input.display().to_string(),
            stderr: "output coincide con input".into(),
        });
    }
    // Garanzia del core, indipendente dalla versione FFmpeg: senza
    // conferma esplicita un output esistente non viene sovrascritto.
    // (FFmpeg datati ignorano -n se non e' tra le opzioni globali.)
    if !overwrite && out.exists() {
        return Err(MediaError::Probe {
            path: input.display().to_string(),
            stderr: format!(
                "output gia' esistente, sovrascrittura non confermata: {}",
                out.display()
            ),
        });
    }
    let mut cmd = Command::new(crate::tools::resolve(crate::tools::Tool::Ffmpeg));
    // +genpts: contenitori senza timestamp (es. AVI con AAC) altrimenti
    // falliscono in remux verso Matroska ("unknown timestamp").
    // -y/-n sono opzioni globali: vanno prima di -i.
    cmd.args(["-v", "error", if overwrite { "-y" } else { "-n" }])
        .args(["-fflags", "+genpts", "-i"])
        .arg(input)
        .args(&spec.ffmpeg_args)
        .arg(&out);
    let res = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            MediaError::ToolMissing("ffmpeg".into())
        } else {
            MediaError::Io(e)
        }
    })?;
    if !res.status.success() {
        // Mai lasciare un output parziale che blocca il retry.
        let _ = std::fs::remove_file(&out);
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
    fn output_esistente_rifiutato_senza_conferma() {
        let dir = std::env::temp_dir().join(format!("ancora-convert-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("clip.mp4");
        std::fs::write(&input, b"x").unwrap();
        std::fs::write(dir.join("clip.mkv"), b"esistente").unwrap();
        let err = convert(&input, Preset::Remux, None, false).unwrap_err();
        assert!(err.to_string().contains("sovrascrittura non confermata"));
        assert_eq!(std::fs::read(dir.join("clip.mkv")).unwrap(), b"esistente");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_args_e_output() {
        assert!(Preset::Remux.ffmpeg_args().contains(&"copy"));
        assert!(Preset::Av1Opus.ffmpeg_args().contains(&"libsvtav1"));
        let out = output_path(Path::new("/media/clip.mov"), Preset::SocialMp4, None);
        assert_eq!(out, PathBuf::from("/media/clip.mp4"));
    }
}
