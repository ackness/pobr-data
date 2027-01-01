use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::pack::{CsdRecord, GamePack, is_valid_sha256_hex};

pub const LOCALE_SCHEMA_VERSION: u32 = 2;

/// Logical metadata for a decoupled `LocalePack`.
/// Supports international client languages (`en`, `zh-TW`, `ja`, `ko`, etc.)
/// and China realm (`zh-CN` / `realm = "china"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocaleMeta {
    pub schema_version: u32,
    pub lang: String,
    pub realm: String,
    pub game_patch: String,
    pub facts_sha256: String,
}

/// Standalone, optional localization pack completely decoupled from `GamePack`.
/// Core calculation never depends on `LocalePack`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalePack {
    pub meta: LocaleMeta,
    pub base_items: BTreeMap<String, String>,
    pub passives: BTreeMap<String, String>,
    pub active_skills: BTreeMap<String, String>,
    pub ascendancies: BTreeMap<String, String>,
    pub csd: Vec<CsdRecord>,
    /// Display-only skill and gem stat descriptions, kept separate from clipboard `csd`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skill_csd: Vec<CsdRecord>,
    /// Display-only per-skill stat descriptions from `specific_skill_stat_descriptions/*.csd`,
    /// keyed by relative stem (e.g. `"abyssal_pact"` or `"ball_lightning/statset_1"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub specific_skill_csd: BTreeMap<String, Vec<CsdRecord>>,
    /// Localized display names for unique jewels referenced by `UniqueJewelLimits`,
    /// keyed by canonical English `Words.Text`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unique_jewel_names: BTreeMap<String, String>,
}

impl LocalePack {
    /// Deserializes a `LocalePack` from JSON bytes, validating schema version and metadata.
    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, String> {
        let pack: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("invalid locale-pack json: {e}"))?;
        let m = &pack.meta;
        (m.schema_version == LOCALE_SCHEMA_VERSION).ok_or_else(|| {
            format!(
                "unsupported locale-pack schema_version: {}",
                m.schema_version
            )
        })?;
        (!m.lang.is_empty()).ok_or("locale-pack meta.lang must be non-empty")?;
        (!m.game_patch.is_empty()).ok_or("locale-pack meta.game_patch must be non-empty")?;
        matches!(m.realm.as_str(), "international" | "china")
            .ok_or_else(|| format!("unsupported locale-pack meta.realm '{}'", m.realm))?;
        is_valid_sha256_hex(&m.facts_sha256).ok_or("invalid locale-pack meta.facts_sha256")?;
        pack.unique_jewel_names
            .iter()
            .all(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
            .ok_or("invalid locale-pack unique_jewel_names entry")?;
        Ok(pack)
    }

    /// Validates that this `LocalePack` matches the given `GamePack`'s patch and facts digest.
    pub fn validate_against(&self, game: &GamePack) -> Result<(), String> {
        let (l, g) = (&self.meta, &game.meta);
        (l.game_patch == g.game_patch)
            .ok_or_else(|| format!("locale-pack patch '{}' != '{}'", l.game_patch, g.game_patch))?;
        (l.facts_sha256 == g.facts_sha256).ok_or_else(|| {
            format!(
                "locale-pack facts_sha256 '{}' != '{}'",
                l.facts_sha256, g.facts_sha256
            )
        })?;
        Ok(())
    }

    pub fn display_base_item<'a>(&'a self, id: &str, fallback: &'a str) -> &'a str {
        self.base_items.get(id).map_or(fallback, String::as_str)
    }

    pub fn display_passive<'a>(&'a self, id: &str, fallback: &'a str) -> &'a str {
        self.passives.get(id).map_or(fallback, String::as_str)
    }

    pub fn display_active_skill<'a>(&'a self, id: &str, fallback: &'a str) -> &'a str {
        self.active_skills.get(id).map_or(fallback, String::as_str)
    }
}
