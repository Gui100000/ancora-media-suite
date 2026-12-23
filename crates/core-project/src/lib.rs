//! Schema del progetto aperto: manifest JSON con registro licenze asset.
//! Compatibilita' .otio prevista via crate `otio` (vedi docs/adr/0002).

use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("manifest JSON non valido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("schema_version {0} non supportata (attesa {SCHEMA_VERSION})")]
    UnsupportedVersion(u32),
    #[error("manifest non valido: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub schema_version: u32,
    pub name: String,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub path: String,
    pub kind: AssetKind,
    pub license: License,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Video,
    Audio,
    Image,
    Subtitle,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct License {
    pub spdx: String,
    pub attribution: Option<String>,
    pub source_url: Option<String>,
}

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            name: name.into(),
            assets: Vec::new(),
        }
    }

    /// Controlli strutturali: versione schema, nome, id univoci e non vuoti.
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(ManifestError::UnsupportedVersion(self.schema_version));
        }
        if self.name.trim().is_empty() {
            return Err(ManifestError::Invalid("name vuoto".into()));
        }
        let mut ids = std::collections::HashSet::new();
        for asset in &self.assets {
            if asset.id.trim().is_empty() || asset.path.trim().is_empty() {
                return Err(ManifestError::Invalid("asset con id o path vuoto".into()));
            }
            if !ids.insert(&asset.id) {
                return Err(ManifestError::Invalid(format!(
                    "id asset duplicato: {}",
                    asset.id
                )));
            }
        }
        Ok(())
    }

    /// Export manifest JSON (schema versionato), validato prima di scrivere.
    pub fn to_json(&self) -> Result<String, ManifestError> {
        self.validate()?;
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Import manifest JSON con validazione completa.
    pub fn from_json(text: &str) -> Result<Self, ManifestError> {
        let project: Self = serde_json::from_str(text)?;
        project.validate()?;
        Ok(project)
    }

    /// Asset senza licenza dichiarata: bloccano il pre-flight di pubblicazione.
    pub fn unlicensed_assets(&self) -> Vec<&Asset> {
        self.assets
            .iter()
            .filter(|a| a.license.spdx.trim().is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_json() {
        let mut p = Project::new("demo");
        p.assets.push(Asset {
            id: "a1".into(),
            path: "media/clip.mp4".into(),
            kind: AssetKind::Video,
            license: License {
                spdx: "CC-BY-4.0".into(),
                attribution: None,
                source_url: None,
            },
        });
        let s = serde_json::to_string(&p).unwrap();
        let back: Project = serde_json::from_str(&s).unwrap();
        assert_eq!(p, back);
        assert!(back.unlicensed_assets().is_empty());
    }

    #[test]
    fn manifest_export_import_e_validazione() {
        let mut p = Project::new("demo");
        p.assets.push(Asset {
            id: "a1".into(),
            path: "media/clip.mp4".into(),
            kind: AssetKind::Video,
            license: License {
                spdx: String::new(),
                attribution: None,
                source_url: None,
            },
        });
        let json = p.to_json().unwrap();
        let back = Project::from_json(&json).unwrap();
        assert_eq!(p, back);
        assert_eq!(back.unlicensed_assets().len(), 1);

        // Versione schema futura: rifiutata, niente import silenzioso.
        let future = json.replace("\"schema_version\": 1", "\"schema_version\": 99");
        assert!(matches!(
            Project::from_json(&future),
            Err(ManifestError::UnsupportedVersion(99))
        ));

        // Id duplicati rifiutati.
        let mut dup = p.clone();
        dup.assets.push(dup.assets[0].clone());
        assert!(dup.validate().is_err());
        assert!(Project::from_json("{non json").is_err());
    }
}
