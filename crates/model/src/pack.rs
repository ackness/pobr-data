use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use crate::pack_domains::{
    ArmourProps, BaseItemRecord, ClassRecord, FlaskProps, ItemClassRecord, MonsterLevelRecord,
    MonsterVarietyRecord, PassiveNodeRecord, SkillLevelRecord, UnlockConstraint, WeaponProps,
};

pub const PACK_SCHEMA_VERSION: u32 = 18;

/// Logical metadata and SHA-256 lineage of a compiled `GamePack`.
/// Never contains host paths or environment details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackMeta {
    pub schema_version: u32,
    pub game_patch: String,
    pub realm: String,
    pub facts_sha256: String,
}

/// Native stat entry from `facts/tables/Stats.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_local: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unscalable: bool,
}

/// Ordered stat slot range on a native `Mods.json` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModStatRange {
    pub stat_id: String,
    pub min: i32,
    pub max: i32,
    pub is_local: bool,
}

/// Compact native mod entry compiled directly from `facts/tables/Mods.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModRecord {
    pub id: String,
    pub domain: u16,
    pub generation_type: u16,
    pub level: u16,
    pub stats: Vec<ModStatRange>,
    /// Native `Mods.ImplicitTags` bitmask projected through `AffinityTypes`.
    /// `None` only on older schema-18 packs that predate per-mod affinity tags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affinity_tags: Option<u32>,
    /// Native `Mods.Families` row IDs for mod-group mutual-exclusivity checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub families: Vec<u32>,
}

impl ModRecord {
    pub fn is_stolen_modifier(&self) -> bool {
        self.domain == 3
            && self.id.starts_with("PlayerMonster")
            && !self.stats.is_empty()
            && self
                .stats
                .iter()
                .all(|s| !s.is_local && s.min == s.max && s.min != 0)
    }
}

/// Single branch of a native CSD description group.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CsdBranch {
    pub conditions: Vec<String>,
    pub template: String,
    /// Native value = displayed value × scale + offset, indexed by stat, not placeholder order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<[f64; 2]>,
}

/// Ordered-stat CSD description record from `stat-descriptions/item-descriptions`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CsdRecord {
    pub ids: Vec<String>,
    pub lang: Option<String>,
    pub branches: Vec<CsdBranch>,
}

/// Native skill/support stat set preserving authored, inherited, ignored, quality, and type-filter data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillStatSetRecord {
    pub effect_id: String,
    pub set_id: String,
    pub set_index: u8,
    pub is_support: bool,
    /// Non-zero for effects whose level is copied from the supported gem.
    #[serde(skip_serializing_if = "crate::pack_domains::is_zero")]
    pub socket_level_cap: u16,
    pub is_primary: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub use_set_attack_multi: bool,
    pub constant_stats: Vec<(String, f64)>,
    pub implicit_stats: Vec<String>,
    pub ignored_stats: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skill_types: Vec<String>,
    /// Native gem tags include attribute requirements and can differ from support eligibility.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gem_tags: Vec<String>,
    /// Native SkillGems.GemColour for socketable supports. White grants no RGB bonus.
    #[serde(skip_serializing_if = "crate::pack_domains::is_zero")]
    pub support_colour: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub minion_skill_types: Vec<String>,
    /// Unique player-summoned variety for a skill explicitly tagged CreatesPackCompanion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pack_member: Option<String>,
    /// Permille stat values per 1% gem quality applicable to this stat set.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quality_stats: Vec<(String, i32)>,
    /// Alternate permille stat values per 1% gem quality enabled by Advanced Thaumaturgy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternate_quality_stats: Vec<(String, i32)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_skill_types: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excluded_skill_types: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added_skill_types: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added_minion_skill_types: Vec<String>,
    #[serde(skip_serializing_if = "crate::pack_domains::is_zero")]
    pub ignore_minion_types: bool,
    /// Additional active effect IDs granted by this gem/support from `GemEffects.AdditionalGrantedEffects`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_granted_effects: Vec<String>,
    /// Support gem family IDs from `SupportGems.Family` -> `SupportGemFamily.Id` for mutual-exclusivity checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gem_families: Vec<String>,
    /// True for Lineage support gems (`SupportGems.IsLineage`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_lineage: bool,
    /// Native `SkillGems.CraftingTypes` row IDs indicating which uncut gem pools can craft this skill.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub crafting_types: Vec<u16>,
    /// True when every `SkillGems` row linked to this effect has empty `CraftingTypes` (cannot be cut from uncut gems).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncraftable_gem: bool,
    /// Native `TacticianTotemBuffs` template ID in `buff_templates` for deployed totems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tactician_buff: Option<String>,
}

impl SkillLevelRecord {
    pub fn has_cost(&self) -> bool {
        self.base_mana_cost > 0 || !self.other_costs.is_empty()
    }

    pub fn stat(&self, id: &str) -> Option<f64> {
        self.level_stats
            .iter()
            .find_map(|(k, v)| (k == id).then_some(f64::from(*v)))
    }

    pub fn attack_multiplier(&self) -> Option<f64> {
        self.base_multiplier
            .map(|v| (1. + f64::from(v) / 10_000.).max(0.))
    }

    // Secondary spell sets store a signed correction to the same level's primary chance.
    pub fn spell_crit_pct(&self, pack: &GamePack) -> f64 {
        let base = if self.set_index == 0 {
            None
        } else {
            pack.find_skill_level(&self.effect_id, 0, self.level)
                .and_then(|r| r.spell_crit_chance)
        };
        (f64::from(base.unwrap_or(0)) + f64::from(self.spell_crit_chance.unwrap_or(0))) / 100.
    }

    // Non-weapon attacks may store their intrinsic crit in either native column.
    pub fn intrinsic_crit(&self) -> f64 {
        self.attack_crit_chance
            .filter(|&v| v != 0)
            .or(self.spell_crit_chance)
            .map_or(5., |v| f64::from(v) / 100.)
    }

    // A support can have its own cooldown without granting one to the linked skill.
    pub fn granted_cooldown(&self, set: &SkillStatSetRecord) -> Option<(f64, u16)> {
        (self.cooldown_ms > 0 && set.added_skill_types.iter().any(|t| t == "Cooldown"))
            .then_some((f64::from(self.cooldown_ms), self.stored_uses))
    }

    pub fn cost_factor(&self) -> f64 {
        f64::from(self.cost_multiplier) / 100.
    }
}

impl SkillStatSetRecord {
    pub fn support_counts<'a>(links: impl Iterator<Item = &'a Self>) -> [u32; 3] {
        let mut counts = [0; 3];
        for set in links {
            if let 1..=3 = set.support_colour {
                counts[usize::from(set.support_colour - 1)] += 1;
            }
        }
        counts
    }

    /// Classify always-on effects, including native level rows that lack the Buff tag.
    pub fn is_buff(&self, level: Option<&SkillLevelRecord>, in_demon_form: bool) -> bool {
        if self.is_support {
            return false;
        }
        let has = |tag| crate::skills::has_ci(&self.skill_types, tag);
        self.empowering_cry()
            || self.supported_mark()
            || self.spell_buff()
            || has("CreatesPackCompanion")
            || has("Herald")
            || has("AppliesCurse")
            || has("Banner") && has("Buff")
            || (has("Aura")
                && !self
                    .implicit_stats
                    .iter()
                    .any(|x| x == "curse_apply_as_aura"))
            || self.persistent_buff()
            || (has("Buff")
                && has("EmpowersOtherSkill")
                && self.constant("empower_barrage_base_number_of_barrage_repeats") > 0.)
            || self.has_stat(level, |id| {
                (in_demon_form && id == crate::skills::DEMON_DAMAGE)
                    || [
                        "base_skill_buff_",
                        "base_skill_aura_buff_",
                        "archmage_",
                        "charge_mastery_",
                        "wind_dancer_evasion_",
                        "scavenged_plating_armour_",
                        "trinity_damage_",
                    ]
                    .iter()
                    .any(|s| id.starts_with(s))
            })
    }

    fn persistent_buff(&self) -> bool {
        let has = |tag| crate::skills::has_ci(&self.skill_types, tag);
        has("Buff") && has("Persistent") && !has("CreatesMinion") && !has("Meta")
    }

    /// Inspect a reservation without adding a default weapon hit or applying its links twice.
    pub fn projects_buff(&self) -> bool {
        let has = |tag| crate::skills::has_ci(&self.skill_types, tag);
        self.pack_member.is_some()
            || self.empowering_cry()
            || self.supported_mark()
            || self.spell_buff()
            || has("Buff") && has("Banner") && !has("Hit")
            || has("Herald")
            || self.persistent_buff()
                && !["Hit", "Attack", "DamageOverTime"]
                    .iter()
                    .any(|tag| has(tag))
    }

    pub fn has_stat(
        &self,
        level: Option<&SkillLevelRecord>,
        matches: impl Fn(&str) -> bool,
    ) -> bool {
        self.constant_stats.iter().any(|(id, _)| matches(id))
            || level.is_some_and(|lv| lv.level_stats.iter().any(|(id, _)| matches(id)))
    }

    pub fn constant(&self, id: &str) -> f64 {
        self.constant_stats
            .iter()
            .filter(|(k, _)| k == id)
            .map(|(_, v)| v)
            .sum()
    }

    pub fn quality(&self, q: i64) -> impl Iterator<Item = (&str, f64)> {
        self.quality_with_alternate(q, false)
    }

    pub fn quality_with_alternate(
        &self,
        q: i64,
        alternate: bool,
    ) -> impl Iterator<Item = (&str, f64)> {
        let alt = if alternate {
            self.alternate_quality_stats.as_slice()
        } else {
            &[]
        };
        self.quality_stats
            .iter()
            .chain(alt)
            .filter_map(move |(k, pm)| {
                let value = q * i64::from(*pm) / 1000;
                (value != 0).then_some((k.as_str(), value as f64))
            })
    }

    pub fn has_quality_stat(&self, id: &str, alternate: bool) -> bool {
        self.quality_stats.iter().any(|(key, _)| key == id)
            || (alternate
                && self
                    .alternate_quality_stats
                    .iter()
                    .any(|(key, _)| key == id))
    }

    pub fn life_reservation_per_spirit(&self) -> f64 {
        self.constant("skill_reserves_X_life_permyriad_per_spirit_instead_of_spirit") / 100.
    }
}

/// One socketable grant for the eligible item classes, before local item scaling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocketGrant {
    pub kind: String,
    pub category: String,
    pub classes: Vec<u16>,
    #[serde(default, skip_serializing_if = "crate::pack_domains::is_zero")]
    pub required_level: u16,
    pub effect_stat: Option<String>,
    pub stats: Vec<(String, i32, bool)>,
    pub bonded: Vec<(String, i32, bool)>,
}

/// Fixed values and flags from a native player buff, keyed by the granted stat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuffTemplate {
    pub duration: f64,
    pub stats: BTreeMap<String, i32>,
}

/// A selected affinity unlocks one stat per matching equipped item, in client order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Affinity {
    pub tag: u32,
    pub stats: Vec<(String, i32)>,
}

/// Compact unique-item (`domain == 1 && generation_type == 3`, excluding base implicits)
/// modifier signature for disambiguating stats whose coarse `Affinities.modifiers[stat][1]`
/// intersection and union differ.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct UniqueModAffinity {
    /// Ordered `(stat_id, min, max)` slots from the native `Mods` row.
    pub stats: Vec<(String, i32, i32)>,
    /// Native `Mods.ImplicitTags` bitmask projected through `AffinityTypes`.
    pub tags: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Affinities {
    pub tags: BTreeMap<String, u32>,
    /// Possible modifier tags by stat on non-unique and unique items, as intersection/union.
    pub modifiers: BTreeMap<String, [Option<[u32; 2]>; 2]>,
    pub choices: BTreeMap<String, BTreeMap<u16, Affinity>>,
    /// Disambiguation signatures for unique-item explicit mods touching stats whose
    /// `modifiers[stat][1]` intersection and union differ.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unique_mods: Vec<UniqueModAffinity>,
}

/// Inherent item-granted skill linkage compiled from `ItemInherentSkills`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemGrantedSkill {
    /// Sorted `BaseItemTypes.Id` values whose `ItemInherentSkills` row grants this effect.
    pub base_items: Vec<String>,
    /// True when `ItemInherentSkills.NoReservation` waives reservation on these base items.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_reservation: bool,
}

/// Unique jewel socket cap from `UniqueJewelLimits` or native group rules (such as `Historic`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JewelLimit {
    pub limit: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// Single immutable offline-compiled runtime pack consumed by `pobr-core`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GamePack {
    pub meta: PackMeta,
    pub stats: Vec<StatRecord>,
    pub mods: Vec<ModRecord>,
    pub csd: Vec<CsdRecord>,
    pub skill_sets: Vec<SkillStatSetRecord>,
    pub passives: Vec<PassiveNodeRecord>,
    /// Playable class starting attributes, passive tree start node, and ascendancy IDs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, ClassRecord>,
    /// Class effects replace the definition, never its position or graph identity.
    pub class_overrides: BTreeMap<String, BTreeMap<u32, u32>>,
    pub base_items: Vec<BaseItemRecord>,
    /// Native `ItemClasses` row index -> class ID, display name, 2H flag, socket cap, and flags.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub item_classes: BTreeMap<u16, ItemClassRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub socket_grants: BTreeMap<String, Vec<SocketGrant>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub buff_templates: BTreeMap<String, BuffTemplate>,
    pub skill_levels: Vec<SkillLevelRecord>,
    pub monster_levels: Vec<MonsterLevelRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub monster_varieties: Vec<MonsterVarietyRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minion_level_scaling: Vec<(u16, u16)>,
    pub legacies: BTreeMap<String, Vec<(String, i32)>>,
    pub affinities: Affinities,
    /// `PassiveJewelSlots` row index -> `PassiveSkillGraphId` (for WeGame `PassiveJewel_<n>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jewel_slots: Vec<(u32, u32)>,
    /// Native size ID -> [radius, ring inner, ring outer] in passive tree coordinates.
    pub jewel_radii: BTreeMap<String, [u16; 3]>,
    pub constants: crate::pack_domains::GameConstants,
    /// Complete official `GameConstants` map (`Id` -> `Value / Divisor`) for mechanics beyond the fixed subset.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_constants: BTreeMap<String, f64>,
    /// `BaseItemTypes.Id` (gem) or `ActiveSkills.Id` -> primary `GrantedEffects.Id`.
    pub gem_effects: BTreeMap<String, String>,
    /// Transformed effect ID to original effect ID via SkillGems.BaseSkillGem.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub base_skill_effects: BTreeMap<String, String>,
    /// Native SkillGemsForUniqueStat.Index -> gem BaseItemTypes.Id.
    pub specific_gems: BTreeMap<u16, String>,
    /// Tree effect ID -> native grant and optional generic effect for the same ActiveSkill.
    pub passive_skills: BTreeMap<u32, (String, Option<String>)>,
    /// `GrantedEffects.Id` -> inherent base-item grant metadata from `ItemInherentSkills`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub item_granted_skills: BTreeMap<String, ItemGrantedSkill>,
    /// Unique jewel name (`Words.Text`) or native Historic identity -> socket limit rule.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub jewel_limits: BTreeMap<String, JewelLimit>,
}

pub(crate) fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl GamePack {
    /// Deserializes a `GamePack` from JSON bytes, validating schema version and metadata.
    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, String> {
        let mut pack: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("invalid game-pack json: {e}"))?;
        let m = &pack.meta;
        (m.schema_version == PACK_SCHEMA_VERSION)
            .ok_or_else(|| format!("unsupported game-pack schema_version: {}", m.schema_version))?;
        (!m.game_patch.is_empty()).ok_or("game-pack meta.game_patch must be non-empty")?;
        (m.realm == "international").ok_or_else(|| {
            format!(
                "game-pack meta.realm must be 'international', got '{}'",
                m.realm
            )
        })?;
        is_valid_sha256_hex(&m.facts_sha256).ok_or("invalid game-pack meta.facts_sha256")?;
        pack.csd
            .iter()
            .all(|c| c.lang.is_none())
            .ok_or("game-pack csd must have lang = null")?;
        let transformed = !pack.base_skill_effects.is_empty();
        if let Some(mv) = pack.monster_varieties.iter().find(|mv| {
            mv.experience_mult.is_some() != transformed
                || mv
                    .experience_mult
                    .is_some_and(|x| x.get() > i32::MAX as u32)
                || !mv.resists.iter().all(|&r| (-1000..=1000).contains(&r))
                || [
                    mv.life_mult,
                    mv.damage_mult,
                    mv.attack_speed_ms,
                    mv.attack_crit_bp,
                ]
                .into_iter()
                .any(|x| x < 0)
        }) {
            return Err(format!(
                "monster_variety `{}` has out-of-range fields",
                mv.id
            ));
        }
        pack.monster_levels
            .iter()
            .all(|m| m.minion_damage.is_finite() && m.minion_damage >= 0.0)
            .ok_or("invalid monster_levels minion_damage")?;
        pack.monster_levels
            .iter()
            .flat_map(|m| m.leech_resistance)
            .all(|bp| bp <= 10000)
            .ok_or("invalid monster leech resistance")?;
        pack.skill_sets
            .iter()
            .all(|s| s.constant_stats.iter().all(|(_, v)| v.is_finite()))
            .ok_or("non-finite skill_sets constant_stats")?;
        pack.specific_gems
            .iter()
            .all(|(index, id)| *index > 0 && pack.gem_effects.contains_key(id))
            .ok_or("invalid specific gem reference")?;
        pack.constants.validate()?;
        pack.extra_constants
            .iter()
            .all(|(k, v)| !k.is_empty() && v.is_finite())
            .ok_or("invalid extra_constants entry")?;
        pack.sort_for_lookup();
        (!transformed || !pack.monster_varieties.is_empty())
            .ok_or("missing transformed monster inputs")?;
        pack.base_skill_effects
            .iter()
            .all(|(effect, base)| {
                !pack.base_skill_effects.contains_key(base)
                    && [effect, base].into_iter().all(|id| {
                        !id.trim().is_empty()
                            && pack.primary_skill_set(id).is_some_and(|s| !s.is_support)
                    })
            })
            .ok_or("invalid base skill gem reference")?;
        pack.classes
            .values()
            .filter_map(|c| c.start_node)
            .all(|gid| pack.passive(gid).is_some())
            .ok_or("invalid class start_node")?;
        pack.class_overrides
            .values()
            .flatten()
            .all(|(&node, &effect)| pack.passive(node).is_some() && pack.passive(effect).is_some())
            .ok_or("invalid class passive replacement")?;
        pack.passives
            .iter()
            .filter_map(|p| p.unlock_constraint.as_ref())
            .all(|uc| {
                uc.ascendancy.as_deref().is_none_or(|a| !a.is_empty())
                    && (uc.ascendancy.is_some() || !uc.nodes.is_empty())
                    && uc.nodes.iter().all(|&id| pack.passive(id).is_some())
            })
            .ok_or("invalid passive unlock_constraint")?;
        pack.passives
            .iter()
            .filter_map(|p| p.multiple_choice_parent)
            .all(|parent| pack.passive(parent).is_some())
            .ok_or("invalid passive multiple_choice_parent")?;
        pack.item_classes
            .values()
            .all(|c| !c.id.is_empty() && c.max_sockets <= 2)
            .ok_or("invalid item_classes entry")?;
        let valid_stat_id = |id: &str| {
            !id.is_empty()
                && id == id.trim()
                && pack
                    .stats
                    .binary_search_by(|s| s.id.as_str().cmp(id))
                    .is_ok()
        };
        pack.buff_templates
            .iter()
            .all(|(id, bt)| {
                !id.is_empty()
                    && id == id.trim()
                    && bt.duration.is_finite()
                    && bt.duration >= 0.0
                    && !bt.stats.is_empty()
                    && bt
                        .stats
                        .iter()
                        .all(|(stat_id, &v)| valid_stat_id(stat_id) && v != 0)
            })
            .ok_or("invalid buff_templates entry")?;
        pack.skill_sets
            .iter()
            .all(|s| {
                s.tactician_buff.as_deref().is_none_or(|id| {
                    s.is_primary
                        && !s.is_support
                        && !id.is_empty()
                        && id == id.trim()
                        && pack.buff_templates.contains_key(id)
                })
            })
            .ok_or("invalid skill_sets tactician_buff reference")?;
        pack.base_items
            .iter()
            .all(|b| {
                if b.max_sockets > 2
                    || !b
                        .granted_skills
                        .iter()
                        .all(|id| pack.primary_skill_set(id).is_some())
                {
                    return false;
                }
                if b.flask_buff_stats.is_empty() {
                    return true;
                }
                if b.flask.is_none() {
                    return false;
                }
                let mut seen = std::collections::BTreeSet::new();
                b.flask_buff_stats
                    .iter()
                    .all(|(id, v)| valid_stat_id(id) && *v != 0 && seen.insert(id.as_str()))
            })
            .ok_or("invalid base item socket cap, granted skill, or flask_buff_stats")?;
        pack.item_granted_skills
            .iter()
            .all(|(effect_id, grant)| {
                pack.primary_skill_set(effect_id).is_some()
                    && !grant.base_items.is_empty()
                    && grant
                        .base_items
                        .iter()
                        .all(|base_id| pack.base_item(base_id).is_some())
            })
            .ok_or("invalid item_granted_skills reference")?;
        pack.jewel_limits
            .iter()
            .all(|(id, rule)| {
                !id.is_empty()
                    && rule.limit > 0
                    && rule.group.as_deref().is_none_or(|g| !g.is_empty())
            })
            .ok_or("invalid jewel_limits entry")?;
        let valid_affinity_mask = pack.affinities.tags.values().fold(0u32, |a, &b| a | b);
        pack.affinities
            .unique_mods
            .iter()
            .all(|m| {
                !m.stats.is_empty()
                    && m.stats
                        .iter()
                        .all(|(id, min, max)| valid_stat_id(id) && min <= max)
                    && (m.tags & !valid_affinity_mask) == 0
            })
            .ok_or("invalid affinities.unique_mods entry")?;
        Ok(pack)
    }

    /// Keep the vectors themselves as indexes. Stable order preserves duplicate priorities.
    pub fn sort_for_lookup(&mut self) {
        self.stats.sort_by(|a, b| a.id.cmp(&b.id));
        self.skill_levels.sort_by(|a, b| {
            a.effect_id
                .cmp(&b.effect_id)
                .then(a.set_index.cmp(&b.set_index))
                .then(a.level.cmp(&b.level))
        });
        self.minion_level_scaling.sort_by_key(|v| v.0);
        self.monster_levels.sort_by_key(|m| m.level);
        self.passives.sort_by_key(|n| n.graph_id);
        self.base_items.sort_by(|a, b| a.id.cmp(&b.id));
        self.mods.sort_by(|a, b| a.id.cmp(&b.id));
        self.skill_sets
            .sort_by(|a, b| a.effect_id.cmp(&b.effect_id));
    }

    pub fn passive(&self, id: u32) -> Option<&PassiveNodeRecord> {
        self.passives
            .binary_search_by_key(&id, |n| n.graph_id)
            .ok()
            .map(|i| &self.passives[i])
    }

    pub fn base_item(&self, id: &str) -> Option<&BaseItemRecord> {
        self.base_items
            .binary_search_by(|b| b.id.as_str().cmp(id))
            .ok()
            .map(|i| &self.base_items[i])
    }

    pub fn item_mod(&self, id: &str) -> Option<&ModRecord> {
        self.native_mod(id).filter(|m| !m.is_stolen_modifier())
    }

    pub fn native_mod(&self, id: &str) -> Option<&ModRecord> {
        self.mods
            .binary_search_by(|m| m.id.as_str().cmp(id))
            .ok()
            .map(|i| &self.mods[i])
    }

    pub fn has_mod_affinity_tags(&self) -> bool {
        self.mods.iter().any(|m| m.affinity_tags.is_some())
    }

    pub fn has_alternate_quality_stats(&self) -> bool {
        self.skill_sets
            .iter()
            .any(|s| !s.alternate_quality_stats.is_empty())
    }

    pub fn find_skill_level(
        &self,
        effect_id: &str,
        set_index: u8,
        level: u16,
    ) -> Option<&SkillLevelRecord> {
        self.skill_levels
            .binary_search_by(|r| {
                r.effect_id
                    .as_str()
                    .cmp(effect_id)
                    .then(r.set_index.cmp(&set_index))
                    .then(r.level.cmp(&level))
            })
            .ok()
            .map(|i| &self.skill_levels[i])
    }

    fn effect_sets(&self, id: &str) -> &[SkillStatSetRecord] {
        let start = self
            .skill_sets
            .partition_point(|s| s.effect_id.as_str() < id);
        let rest = &self.skill_sets[start..];
        &rest[..rest.partition_point(|s| s.effect_id == id)]
    }

    /// A damaging skill may also supply a target effect, directly or via an inbuilt mark.
    pub fn secondary_effect<'a>(
        &'a self,
        owner: &'a SkillStatSetRecord,
    ) -> Option<&'a SkillStatSetRecord> {
        if owner.target_effect().is_some() {
            return Some(owner);
        }
        owner
            .additional_granted_effects
            .iter()
            .filter_map(|id| self.primary_skill_set(id))
            .find(|s| s.supported_mark())
    }

    /// Keep the socketed gem as the owner of its granted effect.
    pub fn buff_set(&self, effect_id: &str) -> Option<(&SkillStatSetRecord, &SkillStatSetRecord)> {
        let owner = self.primary_skill_set(effect_id)?;
        if owner.skill_types.iter().any(|t| t == "Banner")
            && let [grant] = owner.additional_granted_effects.as_slice()
            && let Some(set) = self.primary_skill_set(grant)
            && set.skill_types.iter().any(|t| t == "Banner")
        {
            return Some((owner, set));
        }
        Some((owner, self.secondary_effect(owner).unwrap_or(owner)))
    }

    pub fn monster_level(&self, level: u16) -> Option<&MonsterLevelRecord> {
        self.monster_levels
            .binary_search_by_key(&level, |m| m.level)
            .ok()
            .map(|i| &self.monster_levels[i])
    }

    pub fn primary_skill_set(&self, effect_id: &str) -> Option<&SkillStatSetRecord> {
        self.effect_sets(effect_id).iter().find(|s| s.is_primary)
    }

    pub fn skill_set(&self, effect_id: &str, set_index: u8) -> Option<&SkillStatSetRecord> {
        self.effect_sets(effect_id)
            .iter()
            .find(|s| s.set_index == set_index)
    }

    pub fn skill_level_slice(&self, effect_id: &str, set_index: u8) -> &[SkillLevelRecord] {
        let start = self
            .skill_levels
            .partition_point(|r| (r.effect_id.as_str(), r.set_index) < (effect_id, set_index));
        let end = self
            .skill_levels
            .partition_point(|r| (r.effect_id.as_str(), r.set_index) <= (effect_id, set_index));
        &self.skill_levels[start..end]
    }
}
