//! Preset di conversione esportabili come file JSON con schema versionato.
//!
//! Un preset importato equivale a codice: gli argomenti FFmpeg vengono
//! eseguiti localmente. Importare solo preset di fonte fidata. La validazione
//! blocca comunque le opzioni gestite dal core (`-i`, `-y`, `-n`).

use serde::{Deserialize, Serialize};

use crate::MediaError;
use crate::convert::Preset;

pub const PRESET_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetSpec {
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Estensione del contenitore di output, senza punto (es. "mp4").
    pub extension: String,
    /// Argomenti FFmpeg tra input e output, senza `-i`/`-y`/`-n`.
    pub ffmpeg_args: Vec<String>,
}

impl PresetSpec {
    pub fn validate(&self) -> Result<(), MediaError> {
        let bad = |m: &str| MediaError::InvalidPreset(m.to_string());
        if self.schema_version != PRESET_SCHEMA_VERSION {
            return Err(bad(&format!(
                "schema_version {} non supportata (attesa {PRESET_SCHEMA_VERSION})",
                self.schema_version
            )));
        }
        if self.name.is_empty()
            || self.name.len() > 64
            || !self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(bad("name: solo [A-Za-z0-9_-], 1-64 caratteri"));
        }
        if self.extension.is_empty()
            || self.extension.len() > 10
            || !self.extension.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(bad(
                "extension: solo alfanumerici, 1-10 caratteri, senza punto",
            ));
        }
        if self.ffmpeg_args.is_empty() || self.ffmpeg_args.len() > 64 {
            return Err(bad("ffmpeg_args: da 1 a 64 argomenti"));
        }
        for arg in &self.ffmpeg_args {
            if arg.is_empty() {
                return Err(bad("ffmpeg_args: argomento vuoto"));
            }
            if matches!(arg.as_str(), "-i" | "-y" | "-n") {
                return Err(bad(&format!(
                    "ffmpeg_args: {arg} e' gestito dal core, non dal preset"
                )));
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, MediaError> {
        self.validate()?;
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(text: &str) -> Result<Self, MediaError> {
        let spec: Self = serde_json::from_str(text)?;
        spec.validate()?;
        Ok(spec)
    }

    /// Preset integrati esportabili.
    pub fn builtins() -> Vec<PresetSpec> {
        Preset::all().iter().map(|p| p.spec()).collect()
    }

    pub fn builtin(name: &str) -> Option<PresetSpec> {
        Preset::from_name(name).map(|p| p.spec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_roundtrip_json() {
        for spec in PresetSpec::builtins() {
            let json = spec.to_json().unwrap();
            assert_eq!(PresetSpec::from_json(&json).unwrap(), spec);
        }
        assert_eq!(PresetSpec::builtins().len(), 3);
        assert!(PresetSpec::builtin("social").is_some());
        assert!(PresetSpec::builtin("inesistente").is_none());
    }

    #[test]
    fn validazione_rifiuta_preset_pericolosi_o_invalidi() {
        let mut spec = PresetSpec::builtin("remux").unwrap();
        spec.schema_version = 99;
        assert!(spec.validate().is_err());

        let mut spec = PresetSpec::builtin("remux").unwrap();
        spec.ffmpeg_args = vec!["-i".into(), "/etc/passwd".into()];
        assert!(spec.validate().is_err());

        let mut spec = PresetSpec::builtin("remux").unwrap();
        spec.extension = "../mp4".into();
        assert!(spec.validate().is_err());

        let mut spec = PresetSpec::builtin("remux").unwrap();
        spec.name = "nome con spazi".into();
        assert!(spec.validate().is_err());

        // Campo sconosciuto: schema rigido, niente silenzi.
        let json = r#"{"schema_version":1,"name":"x","extension":"mp4",
                        "ffmpeg_args":["-c","copy"],"extra":true}"#;
        assert!(PresetSpec::from_json(json).is_err());
    }

    #[test]
    fn preset_custom_valido() {
        let json = r#"{"schema_version":1,"name":"web-720p",
                        "description":"H.264 720p per web","extension":"mp4",
                        "ffmpeg_args":["-vf","scale=-2:720","-c:v","libx264",
                                       "-crf","23","-c:a","aac"]}"#;
        let spec = PresetSpec::from_json(json).unwrap();
        assert_eq!(spec.name, "web-720p");
        assert_eq!(spec.extension, "mp4");
    }
}
