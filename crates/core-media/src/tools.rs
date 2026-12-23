//! Tool Manager minimo: rilevamento sidecar esterni (ffmpeg, ffprobe,
//! exiftool) da percorso configurato o PATH, con versione. Nessun download
//! automatico in v0.1: errore chiaro con istruzioni se assenti.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Ffmpeg,
    Ffprobe,
    Exiftool,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "ffmpeg",
            Tool::Ffprobe => "ffprobe",
            Tool::Exiftool => "exiftool",
        }
    }
    fn version_args(self) -> &'static [&'static str] {
        match self {
            Tool::Exiftool => &["-ver"],
            _ => &["-version"],
        }
    }
    pub fn all() -> [Tool; 3] {
        [Tool::Ffmpeg, Tool::Ffprobe, Tool::Exiftool]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolStatus {
    pub tool: Tool,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
}

impl ToolStatus {
    pub fn available(&self) -> bool {
        self.version.is_some()
    }
    /// Messaggio azionabile se lo strumento manca.
    pub fn missing_hint(&self) -> String {
        format!(
            "{} non trovato: installalo e rendilo disponibile nel PATH, \
             oppure configura il percorso esplicito nel Tool Manager",
            self.tool.name()
        )
    }
}

/// Percorsi configurati esplicitamente (es. da impostazioni utente).
#[derive(Debug, Default, Clone)]
pub struct ToolConfig {
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub exiftool: Option<PathBuf>,
}

impl ToolConfig {
    fn configured(&self, tool: Tool) -> Option<&PathBuf> {
        match tool {
            Tool::Ffmpeg => self.ffmpeg.as_ref(),
            Tool::Ffprobe => self.ffprobe.as_ref(),
            Tool::Exiftool => self.exiftool.as_ref(),
        }
    }
}

/// Candidati sidecar impacchettati accanto all'eseguibile, in ordine:
/// `<exe>/tools/<nome>`, `<exe>/<nome>` (con `.exe` su Windows).
pub fn bundled_candidates(exe_dir: &Path, tool: Tool) -> Vec<PathBuf> {
    let file = if cfg!(windows) {
        format!("{}.exe", tool.name())
    } else {
        tool.name().to_string()
    };
    vec![exe_dir.join("tools").join(&file), exe_dir.join(&file)]
}

/// Risolve il programma da eseguire: sidecar impacchettato se presente
/// accanto all'eseguibile, altrimenti nome nudo (ricerca nel PATH).
pub fn resolve(tool: Tool) -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for candidate in bundled_candidates(dir, tool) {
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(tool.name())
}

fn probe_version(program: &std::ffi::OsStr, tool: Tool) -> Option<String> {
    let out = Command::new(program)
        .args(tool.version_args())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next()?.trim().to_string();
    if first.is_empty() { None } else { Some(first) }
}

/// Rileva uno strumento: prima percorso configurato, poi PATH.
pub fn detect(tool: Tool, config: &ToolConfig) -> ToolStatus {
    if let Some(path) = config.configured(tool) {
        let version = probe_version(path.as_os_str(), tool);
        return ToolStatus {
            tool,
            path: version.as_ref().map(|_| path.clone()),
            version,
        };
    }
    let program = resolve(tool);
    let version = probe_version(program.as_os_str(), tool);
    ToolStatus {
        tool,
        path: version.as_ref().map(|_| program),
        version,
    }
}

pub fn detect_all(config: &ToolConfig) -> Vec<ToolStatus> {
    Tool::all().iter().map(|t| detect(*t, config)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percorso_configurato_inesistente_e_assente() {
        let cfg = ToolConfig {
            ffmpeg: Some(PathBuf::from("/nonexistent/ffmpeg-xyz")),
            ..Default::default()
        };
        let s = detect(Tool::Ffmpeg, &cfg);
        assert!(!s.available());
        assert!(s.missing_hint().contains("ffmpeg"));
    }

    #[test]
    fn detect_all_copre_tre_strumenti() {
        let all = detect_all(&ToolConfig::default());
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn candidati_sidecar_impacchettati() {
        let dir = Path::new("/app");
        let c = bundled_candidates(dir, Tool::Ffmpeg);
        assert_eq!(c.len(), 2);
        assert!(c[0].ends_with(if cfg!(windows) {
            "tools/ffmpeg.exe"
        } else {
            "tools/ffmpeg"
        }));
        // Senza sidecar accanto all'eseguibile si ricade sul PATH.
        assert_eq!(
            resolve(Tool::Ffmpeg).file_name().unwrap(),
            if cfg!(windows) {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            }
        );
    }
}
