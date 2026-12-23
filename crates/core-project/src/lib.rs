//! Schema del progetto aperto: manifest JSON con registro licenze asset.
//! Compatibilita' .otio prevista via crate `otio` (vedi docs/adr/0002).

use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;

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
}
