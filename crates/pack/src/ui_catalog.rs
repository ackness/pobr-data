//! Thin UI-only catalog compiled alongside `GamePack` from the same verified tables.
//! Keeps passive tree coordinates, gem/support metadata, and base-item slot categories
//! out of the core calculation pack.

use std::collections::{BTreeMap, BTreeSet};

use pobr_data_model::{GamePack, UnlockConstraint};
use serde::{Deserialize, Serialize};

use crate::{ActiveSkillRow, GemGrant, StatSetRow, TableDoc};

pub const UI_CATALOG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct UiCatalogMeta {
    pub schema_version: u32,
    pub game_patch: String,
    pub realm: String,
    pub facts_sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiAscendancy {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<AscendancyVariant>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AscendancyVariant {
    pub base: String,
    pub overrides: BTreeMap<u32, (u32, UiPassiveEffect)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiClass {
    pub name: String,
    pub base_str: i32,
    pub base_dex: i32,
    pub base_int: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_node: Option<u32>,
    pub ascendancies: Vec<UiAscendancy>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<u32, UiPassiveEffect>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiPassiveNode {
    pub id: u32,
    /// One of: `normal`, `notable`, `keystone`, `jewel_socket`, `ascendancy_start`, `class_start`.
    pub kind: &'static str,
    #[serde(skip_serializing_if = "is_false")]
    pub is_attr: bool,
    #[serde(flatten)]
    pub effect: UiPassiveEffect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unlock_constraint: Option<UnlockConstraint>,
    #[serde(skip_serializing_if = "is_false")]
    pub is_blighted: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub is_free: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multiple_choice_parent: Option<u32>,
    #[serde(skip_serializing_if = "pobr_data_model::pack_domains::is_zero")]
    pub granted_passive_points: i16,
    #[serde(skip_serializing_if = "pobr_data_model::pack_domains::is_zero")]
    pub weapon_passive_points: i16,
    pub x: f64,
    pub y: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub out: Vec<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recipe: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiPassiveEffect {
    pub key: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiStatSet {
    pub index: u8,
    pub set_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiSkillEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stat_sets: Vec<UiStatSet>,
    #[serde(skip_serializing_if = "is_false")]
    pub is_support: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_granted_effects: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_effect: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub reserves_life: bool,
    pub color: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub is_buff: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub is_curse: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub is_minion: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support_text: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gem_families: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub is_lineage: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub uncraftable_gem: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiBaseItem {
    pub id: String,
    pub name: String,
    pub slot_group: &'static str,
    pub drop_level: u16,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "pobr_data_model::pack_domains::is_zero")]
    pub req_str: u16,
    #[serde(skip_serializing_if = "pobr_data_model::pack_domains::is_zero")]
    pub req_dex: u16,
    #[serde(skip_serializing_if = "pobr_data_model::pack_domains::is_zero")]
    pub req_int: u16,
    #[serde(skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(skip_serializing_if = "pobr_data_model::pack_domains::is_zero")]
    pub max_sockets: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub granted_skills: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub no_reservation_grants: bool,
    /// `[damage_min, damage_max, crit_bp, speed_ms]`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon: Option<[i32; 4]>,
    /// `[armour, evasion, energy_shield, block]`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub armour: Option<[i32; 4]>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiMinionEntry {
    pub id: String,
    pub name: String,
    pub skill_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiCatalog {
    pub meta: UiCatalogMeta,
    pub classes: Vec<UiClass>,
    pub passives: Vec<UiPassiveNode>,
    pub skills: Vec<UiSkillEntry>,
    pub bases: Vec<UiBaseItem>,
    pub minions: Vec<UiMinionEntry>,
    pub stolen_mods: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jewel_slots: Vec<(u32, u32)>,
    pub jewel_radii: BTreeMap<String, [u16; 3]>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn currency_recipe_names(pack: &GamePack) -> BTreeMap<String, Option<&str>> {
    let mut by_token: BTreeMap<String, Option<&str>> = BTreeMap::new();
    for base in &pack.base_items {
        if !base.id.starts_with("Metadata/Items/Currency/")
            || base.name.is_empty()
            || base.name.trim() != base.name
            || base.name.starts_with("[DNT")
        {
            continue;
        }
        let token: String = base.name.chars().filter(|c| !c.is_whitespace()).collect();
        by_token
            .entry(token)
            .and_modify(|slot| {
                if *slot != Some(base.name.as_str()) {
                    *slot = None;
                }
            })
            .or_insert(Some(base.name.as_str()));
    }
    by_token
}

fn resolve_recipe(
    gid: u32,
    raw: &[String],
    emotions: &BTreeMap<String, Option<&str>>,
) -> Result<Vec<String>, String> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    if raw.len() != 3 {
        return Err(format!(
            "invalid anoint recipe length {} on passive {gid}",
            raw.len()
        ));
    }
    raw.iter()
        .map(|token| match emotions.get(token) {
            Some(Some(name)) => Ok((*name).to_owned()),
            Some(None) => Err(format!(
                "ambiguous anoint recipe emotion `{token}` on passive {gid}"
            )),
            None => Err(format!(
                "unknown anoint recipe emotion `{token}` on passive {gid}"
            )),
        })
        .collect()
}

fn norm_icon_key(raw: &str) -> String {
    let lower = raw.trim().replace('\\', "/").to_ascii_lowercase();
    for ext in [".dds", ".png", ".webp"] {
        if let Some(stem) = lower.strip_suffix(ext) {
            return stem.to_owned();
        }
    }
    lower
}

fn base_slot_group(id: &str, has_weapon: bool) -> Option<&'static str> {
    if id.contains("/BodyArmours/") {
        Some("body")
    } else if id.contains("/Helmets/") {
        Some("helmet")
    } else if id.contains("/Gloves/") {
        Some("gloves")
    } else if id.contains("/Boots/") {
        Some("boots")
    } else if id.contains("/Shields/") {
        Some("shield")
    } else if id.contains("/Quivers/") {
        Some("quiver")
    } else if id.contains("/Foci/") || id.contains("/Focii/") {
        Some("focus")
    } else if id.contains("/Amulets/") {
        Some("amulet")
    } else if id.contains("/Rings/") {
        Some("ring")
    } else if id.contains("/Belts/") {
        Some("belt")
    } else if id.contains("/Flasks/FourCharm") || id.contains("/Charms/") {
        Some("charm")
    } else if id.contains("/Flasks/") {
        Some("flask")
    } else if id.contains("/Jewels/") {
        Some("jewel")
    } else if id.contains("/Incursion/Arm") {
        Some("arm")
    } else if id.contains("/Incursion/Leg") {
        Some("leg")
    } else if has_weapon
        || id.contains("/Sceptres/")
        || id.contains("/Wands/")
        || id.contains("/Staves/")
    {
        Some("weapon_main")
    } else {
        None
    }
}

pub(super) fn compile(
    pack: &GamePack,
    facts: &crate::Facts,
    active_by_effect: &BTreeMap<&str, &ActiveSkillRow>,
    stat_sets: &BTreeMap<usize, StatSetRow>,
    gems: &BTreeMap<String, GemGrant>,
    passives: &BTreeMap<usize, crate::domains::PassiveSkillRow>,
) -> Result<UiCatalog, String> {
    let ot: OfficialTree = facts.json("Tree")?;
    let recipe_emotions = currency_recipe_names(pack);
    for (&id, node) in &ot.skill_overrides {
        if !node.recipe.is_empty() {
            return Err(format!("unexpected anoint recipe on skill override {id}"));
        }
    }
    let ps_by_id: BTreeMap<_, _> = passives
        .values()
        .filter(|p| !p.id.is_empty())
        .map(|p| (&p.id, p))
        .collect();
    let asc_names: BTreeMap<String, String> = facts
        .table::<AscNameRow>("Ascendancy")?
        .rows
        .into_iter()
        .map(|r| (r.values.id, r.values.name))
        .collect();

    // 1. Passive tree nodes + class start nodes
    let effect = |node: &OtNode| {
        let key = node.id.clone().unwrap_or_default();
        let ps = ps_by_id.get(&key);
        let icon_src = if !node.icon.is_empty() {
            node.icon.as_str()
        } else {
            ps.map_or("", |p| p.icon_dds.as_str())
        };
        UiPassiveEffect {
            key,
            name: node.name.clone(),

            icon: norm_icon_key(icon_src),
            stats: node.stats.clone(),
        }
    };
    let mut class_starts = BTreeMap::new();
    let mut passives: Vec<UiPassiveNode> = Vec::with_capacity(ot.nodes.len());
    let mut placed_ids: BTreeSet<u32> = BTreeSet::new();
    for (k, node) in &ot.nodes {
        let skipped_reason = if k == "root" {
            Some("root")
        } else if k.parse::<u32>().is_err() {
            Some("non-numeric key")
        } else if !matches!((node.x, node.y), (Some(x), Some(y)) if x.is_finite() && y.is_finite())
        {
            Some("missing or non-finite coordinates")
        } else {
            None
        };
        if let Some(reason) = skipped_reason {
            if !node.recipe.is_empty() {
                return Err(format!(
                    "skipped tree node {k} ({reason}) carries unexpected anoint recipe"
                ));
            }
            continue;
        }
        let gid = k.parse::<u32>().expect("validated numeric node key");
        let (x, y) = (node.x.expect("validated x"), node.y.expect("validated y"));
        for &i in &node.class_start_index {
            class_starts
                .insert(i, gid)
                .is_none()
                .ok_or("duplicate class start")?;
        }
        let mut out: Vec<u32> = node
            .out
            .iter()
            .chain(node.in_edges.iter())
            .filter_map(|s| s.parse::<u32>().ok())
            .filter(|&t| t != gid)
            .collect();
        out.sort_unstable();
        out.dedup();
        placed_ids.insert(gid);
        let effect = effect(node);
        let ps = ps_by_id.get(&effect.key);
        let kind = if !node.class_start_index.is_empty() {
            "class_start"
        } else if node.is_ascendancy_start {
            "ascendancy_start"
        } else if node.is_keystone || ps.is_some_and(|p| p.is_keystone) {
            "keystone"
        } else if node.is_notable || ps.is_some_and(|p| p.is_notable) {
            "notable"
        } else if node.is_jewel_socket || ps.is_some_and(|p| p.is_jewel_socket) {
            "jewel_socket"
        } else {
            "normal"
        };
        let recipe = resolve_recipe(gid, &node.recipe, &recipe_emotions)?;
        let packed = pack.passive(gid);
        passives.push(UiPassiveNode {
            id: gid,
            kind,
            is_attr: ps.is_some_and(|p| p.is_attribute),
            effect,
            asc: node.ascendancy_id.clone(),
            unlock_constraint: packed.and_then(|p| p.unlock_constraint.clone()),
            is_blighted: packed.is_some_and(|p| p.is_blighted),
            is_free: packed.is_some_and(|p| p.is_free),
            multiple_choice_parent: packed.and_then(|p| p.multiple_choice_parent),
            granted_passive_points: packed.map_or(0, |p| p.granted_passive_points),
            weapon_passive_points: packed.map_or(0, |p| p.weapon_passive_points),
            x: (x * 10.0).round() / 10.0,
            y: (y * 10.0).round() / 10.0,
            out,
            recipe,
        });
    }
    for p in &mut passives {
        p.out.retain(|id| placed_ids.contains(id));
    }
    passives.sort_by_key(|p| p.id);

    let classes = ot
        .classes
        .into_iter()
        .enumerate()
        .filter(|(_, c)| !c.ascendancies.is_empty())
        .map(|(i, c)| {
            let start_node = class_starts.get(&i).copied();
            let overrides = pack
                .class_overrides
                .get(&c.name)
                .into_iter()
                .flatten()
                .map(|(&id, target)| {
                    let node = ot
                        .skill_overrides
                        .get(target)
                        .ok_or_else(|| format!("missing class passive {target}"))?;
                    Ok((id, effect(node)))
                })
                .collect::<Result<_, String>>()?;
            let mut ascendancies = Vec::new();
            for a in c.ascendancies {
                let Some(id) = a.id else { continue };
                let name = asc_names
                    .get(&id)
                    .cloned()
                    .or(a.name)
                    .unwrap_or_else(|| id.clone());
                if name.starts_with("[DNT") {
                    continue;
                }
                let variant = match a.override_pairs {
                    Some(OverridePairs::Nodes(pairs)) if !pairs.is_empty() => {
                        let mut base = None;
                        let mut overrides = BTreeMap::new();
                        for (source, target) in pairs {
                            let node =
                                ot.nodes.get(&source).ok_or("missing ascendancy position")?;
                            let plane = node
                                .ascendancy_id
                                .as_ref()
                                .ok_or("missing base ascendancy")?;
                            let gid = source.parse().map_err(|_| "invalid ascendancy position")?;
                            let replacement = ot
                                .skill_overrides
                                .get(&target)
                                .ok_or("missing ascendancy effect")?;
                            if *base.get_or_insert(plane) != plane
                                || plane == &id
                                || !placed_ids.contains(&gid)
                                || pack.passive(gid).is_none_or(|n| {
                                    n.ascendancy.as_ref() != Some(plane)
                                        || Some(&n.id) != node.id.as_ref()
                                })
                                || pack.passive(target).is_none_or(|n| {
                                    Some(&n.id) != replacement.id.as_ref()
                                        || n.ascendancy.as_ref().is_some_and(|a| a != &id)
                                })
                                || overrides
                                    .insert(gid, (target, effect(replacement)))
                                    .is_some()
                            {
                                return Err(format!(
                                    "invalid {id} ascendancy replacement {gid}/{target}"
                                ));
                            }
                        }
                        base.map(|name| AscendancyVariant {
                            base: name.clone(),
                            overrides,
                        })
                    }
                    _ => None,
                };
                ascendancies.push(UiAscendancy { id, name, variant });
            }
            Ok(UiClass {
                overrides,
                name: c.name,
                base_str: c.base_str,
                base_dex: c.base_dex,
                base_int: c.base_int,
                start_node,
                ascendancies,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    // 2. Player-usable skills & supports joined with SkillGems/GemEffects/ActiveSkills
    let labels: TableDoc<EffectLabel> = facts.json("GrantedEffectLabels")?;
    let labels = labels.index(|v| v);
    let mut labels_by_set = BTreeMap::new();
    for (&row, set) in stat_sets {
        if let Some(key) = set.label {
            let label = labels.get(&key).ok_or_else(|| {
                format!("GrantedEffectStatSets row {row} references unknown label {key}")
            })?;
            labels_by_set.insert(&set.id, label);
        }
    }

    let mut skills = Vec::new();
    for sets in pack.skill_sets.chunk_by(|a, b| a.effect_id == b.effect_id) {
        let Some(ss) = sets.iter().find(|s| s.is_primary) else {
            continue;
        };
        let gm = gems.get(&ss.effect_id);
        let am = active_by_effect
            .get(ss.effect_id.as_str())
            .filter(|a| !a.displayed_name.is_empty());
        // Include only player-facing skills/supports (those backed by a SkillGem or ActiveSkill with a display name).
        let Some(name) = am
            .map(|a| a.displayed_name.clone())
            .or_else(|| gm.map(|g| g.name.clone()))
            .filter(|n| !n.is_empty() && !n.starts_with("[DNT"))
        else {
            continue;
        };
        let has_t = |k: &str| ss.skill_types.iter().any(|t| t.eq_ignore_ascii_case(k));
        let is_curse = has_t("AppliesCurse");
        let is_buff =
            !is_curse && ss.is_buff(pack.skill_level_slice(&ss.effect_id, 0).first(), true);
        let is_minion = !ss.is_support && (has_t("CreatesMinion") || has_t("Minion"));
        let mut stat_sets = Vec::new();
        if sets.len() > 1 && !ss.is_support {
            for set in sets {
                let label = labels_by_set.get(&set.set_id);
                if label.is_some_and(|l| !l.visible || l.text.starts_with("[DNT")) {
                    continue;
                }
                stat_sets.push(UiStatSet {
                    index: set.set_index,
                    set_id: set.set_id.clone(),
                    label: label.map(|l| l.text.clone()),
                });
            }
        }
        skills.push(UiSkillEntry {
            id: ss.effect_id.clone(),
            base_id: gm.and_then(|g| g.base_id.clone()),
            active_id: am.map(|a| a.id.clone()),
            name,
            stat_sets,
            is_support: ss.is_support,
            additional_granted_effects: ss.additional_granted_effects.clone(),
            secondary_effect: pack.secondary_effect(ss).map(|s| s.effect_id.clone()),
            reserves_life: ss.life_reservation_per_spirit() > 0.0,
            color: gm.map_or(0, |g| g.colour),
            types: ss.skill_types.clone(),
            is_buff,
            is_curse,
            is_minion,
            support_text: gm.and_then(|g| g.support_text.clone()),
            allowed: ss.allowed_skill_types.clone(),
            excluded: ss.excluded_skill_types.clone(),
            gem_families: ss.gem_families.clone(),
            is_lineage: ss.is_lineage,
            uncraftable_gem: ss.uncraftable_gem,
        });
    }
    skills.sort_by(|a, b| {
        a.is_support
            .cmp(&b.is_support)
            .then(a.name.cmp(&b.name))
            .then(a.id.cmp(&b.id))
    });

    // 3. Equippable base items
    let mut bases: Vec<UiBaseItem> = pack
        .base_items
        .iter()
        .filter(|b| !b.name.is_empty() && !b.name.starts_with("[DNT"))
        .filter_map(|b| {
            let slot_group = base_slot_group(&b.id, b.weapon.is_some())?;
            Some(UiBaseItem {
                id: b.id.clone(),
                name: b.name.clone(),
                slot_group,
                drop_level: b.drop_level,
                tags: b.tags.clone(),
                req_str: b.req_str,
                req_dex: b.req_dex,
                req_int: b.req_int,
                hidden: b.hidden,
                max_sockets: b.max_sockets,
                granted_skills: b.granted_skills.clone(),
                no_reservation_grants: b.no_reservation_grants,
                weapon: b
                    .weapon
                    .map(|w| [w.damage_min, w.damage_max, w.crit_chance, w.speed_ms]),
                armour: b
                    .armour
                    .map(|a| [a.armour, a.evasion, a.energy_shield, a.block]),
            })
        })
        .collect();
    bases.sort_by(|a, b| {
        a.slot_group
            .cmp(b.slot_group)
            .then(a.drop_level.cmp(&b.drop_level))
            .then(a.name.cmp(&b.name))
            .then(a.id.cmp(&b.id))
    });

    // 4. Player-summonable / notable minions
    let mut minions: Vec<UiMinionEntry> = pack
        .monster_varieties
        .iter()
        .filter(|m| {
            !m.name.is_empty() && (m.id.contains("PlayerSummoned") || m.id.contains("Minion"))
        })
        .map(|m| UiMinionEntry {
            id: m.id.clone(),
            name: m.name.clone(),
            skill_count: m.granted_effects.len().max(1),
        })
        .collect();
    minions.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));

    Ok(UiCatalog {
        meta: UiCatalogMeta {
            schema_version: UI_CATALOG_SCHEMA_VERSION,
            game_patch: pack.meta.game_patch.clone(),
            realm: pack.meta.realm.clone(),
            facts_sha256: pack.meta.facts_sha256.clone(),
        },
        classes,
        passives,
        skills,
        bases,
        minions,
        stolen_mods: pack
            .mods
            .iter()
            .filter(|m| m.is_stolen_modifier())
            .map(|m| m.id.clone())
            .collect(),
        jewel_slots: pack.jewel_slots.clone(),
        jewel_radii: pack.jewel_radii.clone(),
    })
}

#[derive(Deserialize)]
struct OfficialTree {
    #[serde(rename = "skillOverrides")]
    skill_overrides: BTreeMap<u32, OtNode>,
    #[serde(default)]
    classes: Vec<OtClass>,
    #[serde(default)]
    nodes: BTreeMap<String, OtNode>,
}

#[derive(Deserialize)]
struct OtClass {
    name: String,
    #[serde(default)]
    base_str: i32,
    #[serde(default)]
    base_dex: i32,
    #[serde(default)]
    base_int: i32,
    #[serde(default)]
    ascendancies: Vec<OtAsc>,
}

#[derive(Deserialize)]
struct OtAsc {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "overridePairs")]
    override_pairs: Option<OverridePairs>,
}

// GGG represents an empty map with [] in the tree export.
#[derive(Deserialize)]
#[serde(untagged)]
enum OverridePairs {
    Empty([(); 0]),
    Nodes(BTreeMap<String, u32>),
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct OtNode {
    id: Option<String>,
    name: String,
    icon: String,
    class_start_index: Vec<usize>,
    ascendancy_id: Option<String>,
    is_ascendancy_start: bool,
    is_keystone: bool,
    is_notable: bool,
    is_jewel_socket: bool,
    x: Option<f64>,
    y: Option<f64>,
    stats: Vec<String>,
    recipe: Vec<String>,
    out: Vec<String>,
    #[serde(rename = "in")]
    in_edges: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct AscNameRow {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EffectLabel {
    text: String,
    // Both Hidden and MinionInfoHidden clear this flag, independently of description visibility.
    #[serde(rename = "Flag0")]
    visible: bool,
}
