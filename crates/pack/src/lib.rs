//! Compile verified client tables to typed, offline runtime files.

mod domains;
mod ui_catalog;

pub use ui_catalog::UiCatalog;

use pobr_data_model::pack::{
    CsdBranch, CsdRecord, GamePack, JewelLimit, ModRecord, ModStatRange, PACK_SCHEMA_VERSION,
    PackMeta, SkillStatSetRecord, StatRecord, UniqueModAffinity,
};
use pobr_data_model::{LOCALE_SCHEMA_VERSION, LocaleMeta, LocalePack};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

#[derive(Deserialize)]
struct Facts<'a> {
    game_patch: String,
    #[serde(borrow)]
    tables: BTreeMap<String, &'a RawValue>,
}

impl Facts<'_> {
    fn json<T: DeserializeOwned>(&self, name: &str) -> Result<T, String> {
        let raw = self
            .tables
            .get(name)
            .ok_or_else(|| format!("missing native table: {name}"))?;
        serde_json::from_str(raw.get()).map_err(|e| format!("parse {name}: {e}"))
    }

    fn optional_json<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, String> {
        self.tables
            .contains_key(name)
            .then(|| self.json(name))
            .transpose()
    }

    fn table<T: DeserializeOwned>(&self, name: &str) -> Result<TableDoc<T>, String> {
        self.json(name)
    }

    fn ids(&self, name: &str) -> Result<BTreeMap<usize, String>, String> {
        Ok(self.table::<TypeIdRow>(name)?.index(|row| row.id))
    }
}

// CSD names the transformed stat with a 1-based index. Several operations can
// address one value, and different values in the same line can have different units.
fn csd_branch(b: &CsdRawBranch, count: usize) -> Option<CsdBranch> {
    let mut units = Vec::new();
    for [operation, index] in b.quantifier_tokens_raw.array_windows() {
        let Ok(i) = index.parse::<usize>() else {
            continue;
        };
        let op = operation.trim_suffix("_if_required");
        let name = op
            .rsplit_once('_')
            .filter(|(_, precision)| precision.ends_with("dp"))
            .map_or(op, |(q, _)| q);
        let (scale, shift) = match name {
            "negate" => (-1., 0.),
            "negate_and_double" => (-0.5, 0.),
            "double" => (0.5, 0.),
            "multiply_by_four" => (0.25, 0.),
            "times_twenty" => (0.05, 0.),
            "multiply_by_one_hundred" => (0.01, 0.),
            "divide_by_two" => (2., 0.),
            "divide_by_three" => (3., 0.),
            "divide_by_four" => (4., 0.),
            "divide_by_five" => (5., 0.),
            "divide_by_ten" | "deciseconds_to_seconds" => (10., 0.),
            "divide_by_fifteen" => (15., 0.),
            "divide_by_fifty" => (50., 0.),
            "per_minute_to_per_second" => (60., 0.),
            "divide_by_one_hundred" => (100., 0.),
            "divide_by_one_hundred_and_negate" => (-100., 0.),
            "milliseconds_to_seconds" | "divide_by_one_thousand" => (1000., 0.),
            "divide_by_ten_thousand" => (10000., 0.),
            "add_one" => (1., -1.),
            "subtract_one" => (1., 1.),
            "multiplicative_damage_modifier" => (1., -100.),
            "plus_two_hundred" => (1., -200.),
            "canonical_stat"
            | "affliction_reward_type"
            | "display_indexable_support"
            | "specific_skill"
            | "mod_value_to_item_class"
            | "tree_expansion_jewel_passive" => continue,
            q if ["_name", "_index", "_hash", "_affinity"]
                .iter()
                .any(|suffix| q.ends_with(suffix)) =>
            {
                continue;
            }
            _ => return None,
        };
        units.resize(count, [1., 0.]);
        let [factor, offset] = units.get_mut(i.checked_sub(1)?)?;
        *offset += *factor * shift;
        *factor *= scale;
    }
    Some(CsdBranch {
        conditions: b.condition_tokens_raw.clone(),
        template: b.template_raw.clone(),
        units,
    })
}

fn collect_csd_file_records<'a>(
    files: impl IntoIterator<Item = &'a CsdFile>,
    target_lang: Option<&str>,
    skip_empty: bool,
) -> Vec<CsdRecord> {
    let mut csd = Vec::new();
    for file_obj in files {
        for rec in &file_obj.records {
            if rec.kind != "description" || rec.ids.is_empty() {
                continue;
            }
            for group in &rec.groups {
                if group.lang.as_deref() != target_lang {
                    continue;
                }
                let branches: Vec<_> = group
                    .branches
                    .iter()
                    .filter_map(|b| csd_branch(b, rec.ids.len()))
                    .collect();
                if skip_empty && branches.is_empty() {
                    continue;
                }
                csd.push(CsdRecord {
                    ids: rec.ids.clone(),
                    lang: group.lang.clone(),
                    branches,
                });
            }
        }
    }
    csd
}

pub(crate) fn collect_csd_records(csd_doc: &CsdDoc, target_lang: Option<&str>) -> Vec<CsdRecord> {
    collect_csd_file_records(csd_doc.files.values(), target_lang, false)
}

/// Compile ordered display-only skill/gem CSD files and per-skill CSD files onto locale packs
/// without altering `GamePack`.
pub fn compile_skill_csd(locales: &mut [LocalePack], input: &[u8]) -> Result<(), String> {
    let doc: SkillCsdDoc =
        serde_json::from_slice(input).map_err(|e| format!("parse skill_csd: {e}"))?;
    for locale in locales {
        let group = match locale.meta.lang.as_str() {
            "en" => None,
            "zh-CN" => Some("Simplified Chinese"),
            "zh-TW" => Some("Traditional Chinese"),
            other => return Err(format!("unsupported skill_csd locale '{other}'")),
        };
        locale.skill_csd = collect_csd_file_records(&doc.files, group, true);
        locale.specific_skill_csd = doc
            .specific_files
            .iter()
            .filter_map(|(stem, file)| {
                let records = collect_csd_file_records([file], group, true);
                (!records.is_empty()).then(|| (stem.clone(), records))
            })
            .collect();
    }
    Ok(())
}

pub fn compile(input: &[u8]) -> Result<(GamePack, Vec<LocalePack>, UiCatalog), String> {
    let facts: Facts = serde_json::from_slice(input).map_err(|e| e.to_string())?;
    (!facts.game_patch.is_empty()).ok_or("missing game patch")?;
    let stats_table = facts.table::<StatRow>("Stats")?;
    let base_table = facts.table::<domains::BaseItemRow>("BaseItemTypes")?;
    let base_inputs = domains::base_inputs(&facts, &stats_table, &base_table)?;
    let mut stat_by_row: BTreeMap<usize, (String, bool)> = BTreeMap::new();
    let mut stats = Vec::with_capacity(stats_table.rows.len());
    for row in stats_table.rows {
        let is_local = row.values.is_local.unwrap_or(false);
        stat_by_row.insert(row.row, (row.values.id.clone(), is_local));
        stats.push(StatRecord {
            id: row.values.id,
            is_local,
            // Boolean stats have no magnitude even when the row permits scaling.
            unscalable: !row.values.scalable || row.values.semantic == 4,
        });
    }

    let mut affinities = pobr_data_model::pack::Affinities::default();
    let mut tag_masks = BTreeMap::new();
    {
        let tags = facts.ids("Tags")?;
        for row in facts.table::<AffinityType>("AffinityTypes")?.rows {
            let tag = row.values.tag;
            let name = tags.get(&tag).ok_or("unknown affinity tag")?;
            let mask = 1u32
                .checked_shl(row.row.try_into().map_err(|_| "invalid affinity type")?)
                .ok_or("too many affinities")?;
            if tag_masks.insert(tag, mask).is_some()
                || affinities.tags.insert(name.clone(), mask).is_some()
            {
                return Err("duplicate affinity tag".into());
            }
        }
    }

    let mut mod_ids_by_row = BTreeMap::new();
    let mut mods = Vec::new();
    let mut unique_mod_candidates = Vec::new();
    for row in facts.table::<ModRow>("Mods")?.rows {
        let v = row.values;
        // Player versions of stolen modifiers have their own rolls. Skip scripted and aura effects.
        let player_mod = v.domain == 3
            && v.id
                .as_deref()
                .is_some_and(|id| id.starts_with("PlayerMonster"))
            && v.monster_metadata.is_empty()
            && v.monster_on_death.is_empty()
            && v.buff_template.is_none()
            && v.buff_template2.is_empty()
            && v.granted_effects_per_level.is_empty();
        let is_item_affix = v.domain == 1 && matches!(v.generation_type, 1 | 2 | 5);
        let is_base_implicit = base_inputs.implicits.contains(&row.row);
        let rolls = [
            (v.stat1, v.stat1_min, v.stat1_max),
            (v.stat2, v.stat2_min, v.stat2_max),
            (v.stat3, v.stat3_min, v.stat3_max),
            (v.stat4, v.stat4_min, v.stat4_max),
            (v.stat5, v.stat5_min, v.stat5_max),
            (v.stat6, v.stat6_min, v.stat6_max),
            (v.stat7, v.stat7_min, v.stat7_max),
            (v.stat8, v.stat8_min, v.stat8_max),
        ];
        let mask = v
            .implicit_tags
            .iter()
            .filter_map(|t| tag_masks.get(t))
            .fold(0, |a, b| a | b);
        if v.domain == 1 || is_base_implicit {
            for (stat, ..) in &rolls {
                if let Some((id, _)) = stat.and_then(|key| stat_by_row.get(&key)) {
                    let groups = affinities.modifiers.entry(id.clone()).or_default();
                    for (i, group) in groups.iter_mut().enumerate() {
                        if is_base_implicit || i == usize::from(v.generation_type == 3) {
                            let bounds = group.get_or_insert([mask; 2]);
                            bounds[0] &= mask;
                            bounds[1] |= mask;
                        }
                    }
                }
            }
        }
        if v.domain == 1 && v.generation_type == 3 && !is_base_implicit {
            let mut stat_ranges = Vec::new();
            for (stat_fk, min_opt, max_opt) in rolls {
                let Some(fk) = stat_fk else {
                    continue;
                };
                let (stat_id, _) = stat_by_row.get(&fk).ok_or_else(|| {
                    format!(
                        "Mod {} references unknown Stat row {fk}",
                        v.id.as_deref().unwrap_or("<unnamed>")
                    )
                })?;
                let min = min_opt.unwrap_or(0);
                let max = max_opt.unwrap_or(min);
                stat_ranges.push((stat_id.clone(), min.min(max), min.max(max)));
            }
            if !stat_ranges.is_empty() {
                unique_mod_candidates.push(UniqueModAffinity {
                    stats: stat_ranges,
                    tags: mask,
                });
            }
        }
        if !is_item_affix
            && !is_base_implicit
            && !player_mod
            && v.id.as_deref() != Some("UniquePackleader1")
        {
            continue;
        }
        let id = v.id.ok_or("Mod row missing Id")?;
        if is_base_implicit {
            mod_ids_by_row.insert(row.row, id.clone());
        }
        let mut mod_stats = Vec::new();
        for (stat_fk, min_opt, max_opt) in rolls {
            let Some(fk) = stat_fk else {
                continue;
            };
            let (stat_id, is_local) = stat_by_row
                .get(&fk)
                .ok_or_else(|| format!("Mod {id} references unknown Stat row {fk}"))?;
            let min = min_opt.unwrap_or(0);
            let max = max_opt.unwrap_or(min);
            mod_stats.push(ModStatRange {
                stat_id: stat_id.clone(),
                min,
                max,
                is_local: *is_local,
            });
        }
        let mut families: Vec<u32> = v
            .families
            .into_iter()
            .map(|f| u32::try_from(f).map_err(|_| format!("invalid Mods.Families value {f}")))
            .collect::<Result<_, _>>()?;
        families.sort_unstable();
        families.dedup();
        let record = ModRecord {
            id,
            domain: v.domain,
            generation_type: v.generation_type,
            level: v.level,
            stats: mod_stats,
            affinity_tags: Some(mask),
            families,
        };
        if !player_mod || record.is_stolen_modifier() {
            mods.push(record);
        }
    }

    // Compile skill/support stat sets preserving authored vs ignored stat provenance.
    let ge_table = facts.table::<GrantedEffectRow>("GrantedEffects")?;
    let gss_by_row = facts
        .table::<StatSetRow>("GrantedEffectStatSets")?
        .index(|v| v);
    let active_skill_type_by_row = facts.ids("ActiveSkillType")?;
    let minion_types = facts.ids("MinionType")?;
    let active_skills = facts.table::<ActiveSkillRow>("ActiveSkills")?.index(|v| v);

    type QualityEntry = (Vec<i32>, Vec<(String, i32)>);
    let quality_table = facts.table::<QualityStatsRow>("GrantedEffectQualityStats")?;
    let mut quality_by_ge: BTreeMap<usize, Vec<QualityEntry>> = BTreeMap::new();
    let effects_by_row: BTreeMap<_, _> = ge_table.rows.iter().map(|r| (r.row, &r.values)).collect();
    let mut alt_quality_by_ge: BTreeMap<usize, Vec<QualityEntry>> = BTreeMap::new();
    let resolve_quality_pairs = |row_idx: usize,
                                 stats_field: &str,
                                 values_field: &str,
                                 stat_rows: Vec<usize>,
                                 values: Vec<i32>|
     -> Result<Vec<(String, i32)>, String> {
        (stat_rows.len() == values.len()).ok_or_else(|| {
            format!(
                "GrantedEffectQualityStats.json row {row_idx} has mismatched {stats_field} ({}) vs {values_field} ({})",
                stat_rows.len(),
                values.len()
            )
        })?;
        let mut pairs = Vec::with_capacity(stat_rows.len());
        for (stat_fk, permille) in stat_rows.into_iter().zip(values) {
            let (sid, _) = stat_by_row.get(&stat_fk).ok_or_else(|| {
                format!(
                    "GrantedEffectQualityStats.json row {row_idx} references unknown {stats_field} row {stat_fk}"
                )
            })?;
            pairs.push((sid.clone(), permille));
        }
        Ok(pairs)
    };
    for r in quality_table.rows {
        let v = r.values;
        let Some(ge_row) = v.granted_effect else {
            if !v.alternate_stats.is_empty()
                || !v.alternate_stats_values_permille.is_empty()
                || !v.alternate_apply_to_stat_sets.is_empty()
            {
                return Err(format!(
                    "GrantedEffectQualityStats row {} has alternate quality without a granted effect",
                    r.row
                ));
            }
            continue;
        };
        let pairs = resolve_quality_pairs(
            r.row,
            "Stats",
            "StatsValuesPermille",
            v.stats,
            v.stats_values_permille,
        )?;
        if !pairs.is_empty() {
            quality_by_ge
                .entry(ge_row)
                .or_default()
                .push((v.apply_to_stat_sets, pairs));
        }
        let alt_pairs = resolve_quality_pairs(
            r.row,
            "AlternateStats",
            "AlternateStatsValuesPermille",
            v.alternate_stats,
            v.alternate_stats_values_permille,
        )?;
        if alt_pairs.is_empty() && !v.alternate_apply_to_stat_sets.is_empty() {
            return Err(format!(
                "GrantedEffectQualityStats.json row {} has AlternateApplyToStatSets without AlternateStats",
                r.row
            ));
        }
        if !alt_pairs.is_empty() {
            let effect = effects_by_row.get(&ge_row).ok_or_else(|| {
                format!(
                    "GrantedEffectQualityStats row {} has unknown GrantedEffect {ge_row}",
                    r.row
                )
            })?;
            let valid = |idx: &i32| {
                effect
                    .sets()
                    .any(|(i, set)| set.is_some() && i32::from(i) == *idx)
            };
            if !v.alternate_apply_to_stat_sets.iter().all(valid) {
                return Err(format!(
                    "GrantedEffectQualityStats row {} has invalid AlternateApplyToStatSets",
                    r.row
                ));
            }
            alt_quality_by_ge
                .entry(ge_row)
                .or_default()
                .push((v.alternate_apply_to_stat_sets, alt_pairs));
        }
    }

    let resolve_type_list = |rows: &[usize], ge_id: &str| -> Result<Vec<String>, String> {
        let mut out = Vec::with_capacity(rows.len());
        for &tr in rows {
            let tid = active_skill_type_by_row.get(&tr).ok_or_else(|| {
                format!(
                    "GrantedEffects `{ge_id}` references out-of-bounds ActiveSkillType row {tr}"
                )
            })?;
            out.push(tid.clone());
        }
        Ok(out)
    };

    let active_skill_rows: BTreeSet<usize> = active_skills.keys().copied().collect();
    let (buff_templates, tactician_buffs) =
        domains::player_buffs(&facts, &stat_by_row, &active_skill_rows)?;

    let mut effects = BTreeMap::new();
    let mut skill_sets = Vec::with_capacity(ge_table.rows.len());
    let mut pack_types = BTreeMap::new();
    for row in ge_table.rows {
        let ge = row.values;
        if ge.additional_stat_sets.len() > u8::MAX as usize {
            return Err(format!("too many additional stat sets on {}", ge.id));
        }
        for (set_index, set_row) in ge.sets() {
            let Some(set_row) = set_row else { continue };
            let is_primary = set_index == 0;
            let ss = gss_by_row.get(&set_row).ok_or_else(|| {
                format!(
                    "GrantedEffects.json row {} (`{}`) references unknown GrantedEffectStatSet row {set_row}",
                    row.row, ge.id
                )
            })?;
            (ss.constant_stats.len() == ss.constant_stats_values.len()).ok_or_else(|| {
                format!(
                    "mismatched ConstantStats/Values length in stat set `{}` ({} vs {})",
                    ss.id,
                    ss.constant_stats.len(),
                    ss.constant_stats_values.len()
                )
            })?;
            let resolve_stat_fk = |fk: usize, field: &str| -> Result<String, String> {
                stat_by_row.get(&fk).map(|(s, _)| s.clone()).ok_or_else(|| {
                    format!(
                        "GrantedEffectStatSets row {set_row} (`{}`) {field} references unknown Stat row {fk}",
                        ss.id
                    )
                })
            };
            let mut constant_stats = Vec::with_capacity(ss.constant_stats.len());
            for (&stat_fk, &val) in ss.constant_stats.iter().zip(&ss.constant_stats_values) {
                constant_stats.push((resolve_stat_fk(stat_fk, "ConstantStats")?, val));
            }
            let resolve_stats = |rows: &[usize], field| {
                rows.iter()
                    .map(|&fk| resolve_stat_fk(fk, field))
                    .collect::<Result<Vec<_>, _>>()
            };
            let implicit_stats = resolve_stats(&ss.implicit_stats, "ImplicitStats")?;
            let ignored_stats = resolve_stats(&ss.ignored_stats, "IgnoredStats")?;
            let (skill_types, minion_skill_types) =
                if is_primary && let Some(as_row) = ge.active_skill {
                    let active = active_skills.get(&as_row).ok_or_else(|| {
                        format!(
                            "GrantedEffects `{}` references out-of-bounds ActiveSkill row {as_row}",
                            ge.id
                        )
                    })?;
                    let mut tags = resolve_type_list(&active.active_skill_types, &ge.id)?;
                    tags.sort();
                    tags.dedup();
                    let mut mtags = resolve_type_list(&active.minion_active_skill_types, &ge.id)?;
                    mtags.sort();
                    mtags.dedup();
                    (tags, mtags)
                } else {
                    (Vec::new(), Vec::new())
                };
            let collect_quality = |map: &BTreeMap<usize, Vec<QualityEntry>>| {
                let mut out = Vec::new();
                if let Some(qlist) = map.get(&row.row) {
                    for (apply_sets, pairs) in qlist {
                        if apply_sets.is_empty() || apply_sets.contains(&i32::from(set_index)) {
                            out.extend(pairs.iter().cloned());
                        }
                    }
                }
                out
            };
            let quality_stats = collect_quality(&quality_by_ge);
            let alternate_quality_stats = collect_quality(&alt_quality_by_ge);
            if skill_types.iter().any(|id| id == "CreatesPackCompanion")
                && let Some(kind) = ge.minion_type.and_then(|id| minion_types.get(&id))
            {
                pack_types.insert(ge.id.clone(), format!("/{kind}PlayerSummoned"));
            }
            let support_types = |rows: &[usize]| {
                if is_primary && ge.is_support {
                    resolve_type_list(rows, &ge.id)
                } else {
                    Ok(Vec::new())
                }
            };
            skill_sets.push(SkillStatSetRecord {
                socket_level_cap: if is_primary { ge.socket_level_cap } else { 0 },
                effect_id: ge.id.clone(),
                set_id: ss.id.clone(),
                set_index,
                is_support: ge.is_support,
                is_primary,
                use_set_attack_multi: ss.use_set_attack_multi,
                constant_stats,
                implicit_stats,
                ignored_stats,
                skill_types,
                minion_skill_types,
                quality_stats,
                alternate_quality_stats,
                allowed_skill_types: support_types(&ge.allowed_active_skill_types)?,
                excluded_skill_types: support_types(&ge.excluded_active_skill_types)?,
                added_skill_types: support_types(&ge.added_active_skill_types)?,
                added_minion_skill_types: support_types(&ge.added_minion_active_skill_types)?,
                ignore_minion_types: is_primary && ge.ignore_minion_types,
                tactician_buff: if is_primary && !ge.is_support {
                    ge.active_skill
                        .and_then(|as_row| tactician_buffs.get(&as_row).cloned())
                } else {
                    None
                },
                ..Default::default()
            });
        }
        effects.insert(row.row, ge);
    }

    // Only the canonical English descriptions belong in the game pack.
    let csd_doc: CsdDoc = facts.json("Descriptions")?;
    let mut csd = collect_csd_records(&csd_doc, None);

    let bases: BTreeMap<_, _> = base_table.rows.iter().map(|r| (r.row, &r.values)).collect();
    const SKILL_GEMS: &str = "SkillGems";
    let gems = facts.optional_json::<TableDoc<SkillGemLinkRow>>(SKILL_GEMS)?;
    if gems.is_none() {
        return Err(format!("missing verified member: {SKILL_GEMS}"));
    }
    let (gem_effects, mut grants, skill_gem_effects) =
        compile_gem_effects(&facts, gems.as_ref(), &bases, &active_skills, &effects)?;
    compile_support_families(&facts, &skill_gem_effects, &effects, &mut grants)?;
    let gem_bases: BTreeMap<_, _> = gems
        .iter()
        .flat_map(|table| &table.rows)
        .filter_map(|row| {
            let base = bases.get(&row.values.base_item_type?)?;
            Some((row.row, &base.id))
        })
        .collect();
    let mut base_skill_effects = BTreeMap::new();
    for row in gems.iter().flat_map(|table| &table.rows) {
        let Some(base) = row.values.base_skill_gem else {
            continue;
        };
        let single = |key| match skill_gem_effects.get(&key).map(Vec::as_slice) {
            Some([id])
                if skill_sets
                    .iter()
                    .any(|s| s.effect_id == *id && s.is_primary && !s.is_support) =>
            {
                Ok(id.clone())
            }
            _ => Err(format!(
                "invalid BaseSkillGem effect at SkillGems row {key}"
            )),
        };
        let id = single(row.row)?;
        let parent = single(base)?;
        if id == parent || base_skill_effects.insert(id, parent).is_some() {
            return Err(format!(
                "conflicting BaseSkillGem at SkillGems row {}",
                row.row
            ));
        }
    }
    if base_skill_effects
        .values()
        .any(|id| base_skill_effects.contains_key(id))
    {
        return Err("nested BaseSkillGem reference".into());
    }
    let mut specific_gems = BTreeMap::new();
    for row in &facts.table::<SpecificGem>("SkillGemsForUniqueStat")?.rows {
        let v = &row.values;
        let [key] = v.skill_gems.as_slice() else {
            return Err("ambiguous specific gem".into());
        };
        let &base = gem_bases.get(key).ok_or("unknown specific gem base")?;
        if v.index == 0
            || !gem_effects.contains_key(base)
            || specific_gems.insert(v.index, base.clone()).is_some()
        {
            return Err(format!("invalid specific gem index {}", v.index));
        }
    }
    affinities
        .modifiers
        .retain(|_, groups| groups.iter().flatten().any(|b| b[1] != 0));
    let ambiguous_unique: BTreeSet<&str> = affinities
        .modifiers
        .iter()
        .filter_map(|(id, groups)| groups[1].filter(|[lo, hi]| lo != hi).map(|_| id.as_str()))
        .collect();
    unique_mod_candidates.retain(|m| {
        m.stats
            .iter()
            .any(|(id, _, _)| ambiguous_unique.contains(id.as_str()))
    });
    unique_mod_candidates.sort();
    unique_mod_candidates.dedup();
    affinities.unique_mods = unique_mod_candidates;
    let legacies = compile_grants(
        facts.table::<UniqueMagesLegacyRow>("UniqueMagesLegacy")?,
        facts.table::<AffinityRow>("Affinities")?,
        &stat_by_row,
        &mut affinities,
        &mut csd,
    )?;
    let passive_rows = facts
        .table::<domains::PassiveSkillRow>("PassiveSkills")?
        .index(|v| v);
    let (passives, class_overrides, classes) = domains::compile_passives(&facts, &passive_rows)?;
    let monster_varieties = domains::compile_monster_varieties(&facts, &effects)?;

    for set in skill_sets.iter_mut().filter(|s| s.is_primary) {
        if let Some(grant) = grants.get_mut(&set.effect_id) {
            set.additional_granted_effects = std::mem::take(&mut grant.additional);
            set.gem_tags = grant.tags.take().unwrap_or_default();
            set.crafting_types = std::mem::take(&mut grant.crafting_types);
            set.uncraftable_gem = grant.saw_gem && set.crafting_types.is_empty();
            if set.is_support {
                set.support_colour = grant.colour;
                set.gem_families = std::mem::take(&mut grant.families);
                set.is_lineage = grant.is_lineage;
            }
        }
        if let Some(suffix) = pack_types.get(&set.effect_id) {
            // The grant has a MinionType, not a variety FK. Accept only a unique exact native ID.
            let mut candidates = monster_varieties.iter().filter(|v| v.id.ends_with(suffix));
            if let (Some(v), None) = (candidates.next(), candidates.next()) {
                set.pack_member = Some(v.id.clone());
            }
        }
    }

    let active_by_effect: BTreeMap<_, _> = effects
        .values()
        .filter_map(|ge| Some((ge.id.as_str(), active_skills.get(&ge.active_skill?)?)))
        .collect();
    let mut passive_skills = BTreeMap::new();
    for row in passive_rows.values() {
        let Some(gem) = row.granted_skill else {
            continue;
        };
        let node = row.graph_id.ok_or("missing passive grant node")?;
        let grant = gem_bases
            .get(&gem)
            .and_then(|id| gem_effects.get(*id))
            .ok_or_else(|| format!("unknown granted gem {gem} on passive {node}"))?;
        let alias = active_by_effect
            .get(grant.as_str())
            .and_then(|a| gem_effects.get(&a.id))
            .filter(|&id| id != grant);
        if passive_skills
            .insert(node, (grant.clone(), alias.cloned()))
            .is_some()
        {
            return Err(format!("duplicate grant for passive {node}"));
        }
    }

    let (base_items, item_classes, item_granted_skills) = domains::compile_base_items(
        &facts,
        base_table,
        &mod_ids_by_row,
        &base_inputs.socketable_classes,
        &skill_gem_effects,
        &stat_by_row,
    )?;

    let skill_levels = domains::compile_skill_levels(&facts, &effects, &stat_by_row)?;
    let monster_levels = domains::compile_monster_levels(&facts)?;
    let minion_level_scaling = domains::compile_minion_level_scaling(&facts)?;
    let (constants, extra_constants) = compile_constants(&facts)?;
    let mut pack = GamePack {
        meta: PackMeta {
            schema_version: PACK_SCHEMA_VERSION,
            game_patch: facts.game_patch.clone(),
            realm: "international".into(),
            facts_sha256: Sha256::digest(input).iter().fold(
                String::with_capacity(64),
                |mut hex, byte| {
                    write!(hex, "{byte:02x}").unwrap();
                    hex
                },
            ),
        },
        stats,
        mods,
        csd,
        skill_sets,
        passives,
        classes,
        class_overrides,
        base_items,
        item_classes,
        socket_grants: base_inputs.augments,
        buff_templates,
        skill_levels,
        monster_levels,
        monster_varieties,
        minion_level_scaling,
        legacies,
        affinities,
        jewel_slots: Vec::new(),
        jewel_radii: BTreeMap::new(),
        constants,
        extra_constants,
        gem_effects,
        base_skill_effects,
        specific_gems,
        passive_skills,
        item_granted_skills,
        jewel_limits: BTreeMap::new(),
    };
    compile_jewels(&mut pack, &facts, &passive_rows)?;
    pack.sort_for_lookup();
    for set in pack.skill_sets.iter().filter(|s| s.socket_level_cap != 0) {
        let granted = set
            .skill_types
            .iter()
            .any(|id| id == "SkillGrantedBySupport");
        let levels = pack.skill_level_slice(&set.effect_id, 0);
        if !(set.is_support || granted)
            || levels.last().map(|l| l.level) != Some(set.socket_level_cap)
        {
            return Err(format!("invalid socket level limit for {}", set.effect_id));
        }
    }
    let catalog = ui_catalog::compile(
        &pack,
        &facts,
        &active_by_effect,
        &gss_by_row,
        &grants,
        &passive_rows,
    )?;
    let locales = [
        ("en", None),
        ("zh-CN", Some("Simplified Chinese")),
        ("zh-TW", Some("Traditional Chinese")),
    ]
    .into_iter()
    .map(|(lang, group)| LocalePack {
        meta: LocaleMeta {
            schema_version: LOCALE_SCHEMA_VERSION,
            lang: lang.into(),
            realm: pack.meta.realm.clone(),
            game_patch: pack.meta.game_patch.clone(),
            facts_sha256: pack.meta.facts_sha256.clone(),
        },
        csd: collect_csd_records(&csd_doc, group),
        ..Default::default()
    })
    .collect();
    Ok((pack, locales, catalog))
}

#[derive(Deserialize)]
pub(crate) struct TableDoc<T> {
    pub(crate) rows: Vec<TableRow<T>>,
}

impl<T> TableDoc<T> {
    fn index<V>(self, f: impl Fn(T) -> V) -> BTreeMap<usize, V> {
        self.rows
            .into_iter()
            .map(|r| (r.row, f(r.values)))
            .collect()
    }
}

#[derive(Deserialize)]
pub(crate) struct TableRow<T> {
    #[serde(rename = "_row")]
    pub(crate) row: usize,
    pub(crate) values: T,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ModRow {
    implicit_tags: Vec<usize>,
    families: Vec<usize>,
    id: Option<String>,
    domain: u16,
    generation_type: u16,
    level: u16,
    monster_metadata: String,
    monster_on_death: String,
    buff_template: Option<usize>,
    buff_template2: Vec<usize>,
    granted_effects_per_level: Vec<usize>,
    stat1: Option<usize>,
    stat1_min: Option<i32>,
    stat1_max: Option<i32>,
    stat2: Option<usize>,
    stat2_min: Option<i32>,
    stat2_max: Option<i32>,
    stat3: Option<usize>,
    stat3_min: Option<i32>,
    stat3_max: Option<i32>,
    stat4: Option<usize>,
    stat4_min: Option<i32>,
    stat4_max: Option<i32>,
    stat5: Option<usize>,
    stat5_min: Option<i32>,
    stat5_max: Option<i32>,
    stat6: Option<usize>,
    stat6_min: Option<i32>,
    stat6_max: Option<i32>,
    stat7: Option<usize>,
    stat7_min: Option<i32>,
    stat7_max: Option<i32>,
    stat8: Option<usize>,
    stat8_min: Option<i32>,
    stat8_max: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StatRow {
    id: String,
    is_local: Option<bool>,
    #[serde(default)]
    semantic: u8,
    #[serde(rename = "IsScalable", default)]
    scalable: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GrantedEffectRow {
    minion_type: Option<usize>,
    id: String,
    #[serde(default)]
    is_support: bool,
    // Check this unsigned limit against the effect kind and level progression below.
    #[serde(rename = "Unknown6")]
    socket_level_cap: u16,
    #[serde(default)]
    cast_time: u32,
    stat_set: Option<usize>,
    #[serde(default)]
    additional_stat_sets: Vec<usize>,
    active_skill: Option<usize>,
    #[serde(default)]
    allowed_active_skill_types: Vec<usize>,
    #[serde(default)]
    excluded_active_skill_types: Vec<usize>,
    #[serde(default)]
    added_active_skill_types: Vec<usize>,
    #[serde(default)]
    added_minion_active_skill_types: Vec<usize>,
    #[serde(default)]
    ignore_minion_types: bool,
    #[serde(default)]
    cost_types: Vec<usize>,
}

impl GrantedEffectRow {
    fn sets(&self) -> impl Iterator<Item = (u8, Option<usize>)> {
        std::iter::once(self.stat_set)
            .chain(self.additional_stat_sets.iter().copied().map(Some))
            .enumerate()
            .map(|(i, row)| (i as u8, row))
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct QualityStatsRow {
    granted_effect: Option<usize>,
    stats: Vec<usize>,
    stats_values_permille: Vec<i32>,
    apply_to_stat_sets: Vec<i32>,
    alternate_stats: Vec<usize>,
    alternate_stats_values_permille: Vec<i32>,
    alternate_apply_to_stat_sets: Vec<i32>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ActiveSkillRow {
    id: String,
    displayed_name: String,
    active_skill_types: Vec<usize>,
    minion_active_skill_types: Vec<usize>,
}

#[derive(Deserialize)]
struct TypeIdRow {
    #[serde(rename = "Id")]
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StatSetRow {
    id: String,
    label: Option<usize>,
    #[serde(default)]
    use_set_attack_multi: bool,
    #[serde(default)]
    constant_stats: Vec<usize>,
    #[serde(default)]
    constant_stats_values: Vec<f64>,
    #[serde(default)]
    implicit_stats: Vec<usize>,
    #[serde(default)]
    ignored_stats: Vec<usize>,
}

#[derive(Deserialize)]
pub(crate) struct CsdDoc {
    pub(crate) files: BTreeMap<String, CsdFile>,
}

#[derive(Deserialize)]
struct SkillCsdDoc {
    files: Vec<CsdFile>,
    #[serde(default)]
    specific_files: BTreeMap<String, CsdFile>,
}

#[derive(Deserialize)]
pub(crate) struct CsdFile {
    pub(crate) records: Vec<CsdRawRecord>,
}

#[derive(Deserialize)]
pub(crate) struct CsdRawRecord {
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) ids: Vec<String>,
    #[serde(default)]
    pub(crate) groups: Vec<CsdRawGroup>,
}

#[derive(Deserialize)]
pub(crate) struct CsdRawGroup {
    #[serde(default, rename = "declared_language")]
    pub(crate) lang: Option<String>,
    #[serde(default)]
    pub(crate) branches: Vec<CsdRawBranch>,
}

#[derive(Deserialize)]
pub(crate) struct CsdRawBranch {
    #[serde(default)]
    pub(crate) condition_tokens_raw: Vec<String>,
    #[serde(default)]
    pub(crate) quantifier_tokens_raw: Vec<String>,
    #[serde(default)]
    pub(crate) template_raw: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SpecificGem {
    index: u16,
    skill_gems: Vec<usize>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct UniqueMagesLegacyRow {
    name: String,
    stats: Vec<usize>,
    stat_values: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AffinityType {
    tag: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AffinityRow {
    affinity_type: u32,
    affinity_tier: usize,
    key: u16,
    id: String,
    stat1: Option<usize>,
    stat2: Option<usize>,
    stat3: Option<usize>,
    stat4: Option<usize>,
    stat5: Option<usize>,
    stat6: Option<usize>,
    stat7: Option<usize>,
    value1: i32,
    value2: i32,
    value3: i32,
    value4: i32,
    value5: i32,
    value6: i32,
    value7: i32,
}

type Grants = BTreeMap<String, Vec<(String, i32)>>;

fn compile_grants(
    legacies: TableDoc<UniqueMagesLegacyRow>,
    choices: TableDoc<AffinityRow>,
    stat_by_row: &BTreeMap<usize, (String, bool)>,
    affinities: &mut pobr_data_model::pack::Affinities,
    csd: &mut Vec<CsdRecord>,
) -> Result<Grants, String> {
    let mut map = Grants::new();
    let mut labels = BTreeMap::new();
    for row in legacies.rows {
        let v = row.values;
        if v.name.trim().is_empty() {
            return Err("UniqueMagesLegacy row has empty name".to_string());
        }
        (v.stats.len() == v.stat_values.len()).ok_or_else(|| {
            format!(
                "UniqueMagesLegacy `{}` stats/values length mismatch",
                v.name
            )
        })?;
        let mut pairs = Vec::with_capacity(v.stats.len());
        for (fk, val) in v.stats.into_iter().zip(v.stat_values) {
            let (stat_id, _) = stat_by_row.get(&fk).ok_or_else(|| {
                format!(
                    "UniqueMagesLegacy `{}` references unknown Stat row {fk}",
                    v.name
                )
            })?;
            pairs.push((stat_id.clone(), val));
        }
        if !pairs.is_empty() && map.insert(format!("Legacy of {}", v.name), pairs).is_some() {
            return Err(format!("duplicate Mage's Legacy {}", v.name));
        }
    }
    for row in choices.rows {
        let v = row.values;
        if v.id.trim().is_empty() {
            return Err("Affinities row has empty id".to_string());
        }
        let slots = [
            (v.stat1, v.value1),
            (v.stat2, v.value2),
            (v.stat3, v.value3),
            (v.stat4, v.value4),
            (v.stat5, v.value5),
            (v.stat6, v.value6),
            (v.stat7, v.value7),
        ];
        let mut pairs = Vec::new();
        for (fk_opt, val) in slots {
            if let Some(fk) = fk_opt {
                let (stat_id, _) = stat_by_row.get(&fk).ok_or_else(|| {
                    format!("Affinities `{}` references unknown Stat row {fk}", v.id)
                })?;
                pairs.push((stat_id.clone(), val));
            }
        }
        let tier = ["lesser", "medium", "greater"]
            .get(v.affinity_tier)
            .ok_or("invalid affinity tier")?;
        let stat = format!("unique_jewel_conquerors_demand_{tier}_affinity_selection");
        let tag = 1u32
            .checked_shl(v.affinity_type)
            .ok_or("invalid affinity type")?;
        let grant = pobr_data_model::pack::Affinity { tag, stats: pairs };
        if !affinities.tags.values().any(|&v| v == tag)
            || v.key == 0
            || grant.stats.len() != 3 + v.affinity_tier * 2
            || affinities
                .choices
                .entry(stat.clone())
                .or_default()
                .insert(v.key, grant)
                .is_some()
        {
            return Err(format!("invalid affinity {}", v.id));
        }
        let label = labels.entry(stat.clone()).or_insert_with(|| CsdRecord {
            ids: vec![stat],
            ..Default::default()
        });
        label.branches.push(CsdBranch {
            conditions: vec![v.key.to_string()],
            template: format!("Grants {}", v.id),
            ..Default::default()
        });
    }
    csd.extend(labels.into_values());
    Ok(map)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JewelRadiusRow {
    #[serde(rename = "ID")]
    id: String,
    radius: u16,
    ring_inner_radius: u16,
    ring_outer_radius: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GameConstant {
    id: String,
    value: i32,
    divisor: i32,
}

#[derive(Deserialize)]
struct JewelSlotRow {
    #[serde(rename = "Slot")]
    slot: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WordTextRow {
    text: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct UniqueJewelLimitRow {
    jewel_name: Option<usize>,
    limit: i32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SupportGemRow {
    skill_gem: Option<usize>,
    family: Vec<usize>,
    is_lineage: bool,
}

fn compile_constants(
    facts: &Facts,
) -> Result<
    (
        pobr_data_model::pack_domains::GameConstants,
        BTreeMap<String, f64>,
    ),
    String,
> {
    use serde::de::value::{Error, MapDeserializer};
    let table = facts.table::<GameConstant>("GameConstants")?;
    let mut values = BTreeMap::new();
    for row in table.rows {
        let c = row.values;
        let val = f64::from(c.value) / f64::from(c.divisor);
        if c.id.is_empty()
            || c.divisor <= 0
            || !val.is_finite()
            || values.insert(c.id, val).is_some()
        {
            return Err(format!("invalid GameConstants row {}", row.row));
        }
    }
    let rules =
        pobr_data_model::pack_domains::GameConstants::deserialize(
            MapDeserializer::<_, Error>::new(values.iter().map(|(k, v)| (k.as_str(), *v))),
        )
        .map_err(|e| format!("GameConstants: {e}"))?;
    rules.validate()?;
    Ok((rules, values))
}

fn compile_jewels(
    pack: &mut GamePack,
    facts: &Facts,
    passives: &BTreeMap<usize, domains::PassiveSkillRow>,
) -> Result<(), String> {
    let project = |raw| {
        let v = f64::from(raw) * pack.constants.passive_tree_jewel_distance_multiplier;
        (v > 0. && v <= f64::from(u16::MAX))
            .then(|| v.round() as u16)
            .ok_or("invalid jewel distance")
    };
    for r in facts.table::<JewelRadiusRow>("PassiveJewelRadii")?.rows {
        let v = r.values;
        let size = [
            project(v.radius)?,
            project(v.ring_inner_radius)?,
            project(v.ring_outer_radius)?,
        ];
        if size[0] == 0 || size[1] >= size[2] || pack.jewel_radii.insert(v.id, size).is_some() {
            return Err(format!("invalid jewel radius row {}", r.row));
        }
    }
    for r in facts.table::<JewelSlotRow>("PassiveJewelSlots")?.rows {
        if let Some(pk) = r.values.slot
            && let Some(gid) = passives.get(&pk).and_then(|p| p.graph_id)
            && gid > 0
        {
            pack.jewel_slots.push((r.row as u32, gid));
        }
    }
    pack.jewel_slots.sort_unstable();
    let words = facts.table::<WordTextRow>("Words")?.index(|r| r.text);
    for r in facts
        .table::<UniqueJewelLimitRow>("UniqueJewelLimits")?
        .rows
    {
        let v = r.values;
        let word_fk = v
            .jewel_name
            .ok_or_else(|| format!("UniqueJewelLimits row {} missing JewelName", r.row))?;
        let name = words
            .get(&word_fk)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "UniqueJewelLimits row {} references unknown or empty Words row {word_fk}",
                    r.row
                )
            })?;
        let limit = u8::try_from(v.limit)
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("invalid jewel limit {} for `{name}`", v.limit))?;
        if pack
            .jewel_limits
            .insert(name.clone(), JewelLimit { limit, group: None })
            .is_some()
        {
            return Err(format!("duplicate UniqueJewelLimits entry `{name}`"));
        }
    }
    const HISTORIC_STAT: &str = "local_is_alternate_tree_jewel";
    const TIMELESS_BASE: &str = "Metadata/Items/Jewels/JewelTimeless";
    if pack.stats.iter().any(|s| s.id == HISTORIC_STAT) {
        pack.jewel_limits.insert(
            HISTORIC_STAT.into(),
            JewelLimit {
                limit: 1,
                group: Some("Historic".into()),
            },
        );
    }
    if pack.base_items.iter().any(|b| b.id == TIMELESS_BASE) {
        pack.jewel_limits.insert(
            TIMELESS_BASE.into(),
            JewelLimit {
                limit: 1,
                group: Some("Historic".into()),
            },
        );
    }
    Ok(())
}

fn compile_support_families(
    facts: &Facts,
    skill_gem_effects: &BTreeMap<usize, Vec<String>>,
    effects: &BTreeMap<usize, GrantedEffectRow>,
    grants: &mut BTreeMap<String, GemGrant>,
) -> Result<(), String> {
    let families = facts.ids("SupportGemFamily")?;
    let is_support_by_id: BTreeMap<&str, bool> = effects
        .values()
        .map(|ge| (ge.id.as_str(), ge.is_support))
        .collect();
    for r in facts.table::<SupportGemRow>("SupportGems")?.rows {
        let v = r.values;
        if v.family.is_empty() && !v.is_lineage {
            continue;
        }
        let sg_row = v
            .skill_gem
            .ok_or_else(|| format!("SupportGems row {} missing SkillGem", r.row))?;
        let effs = skill_gem_effects.get(&sg_row).ok_or_else(|| {
            format!(
                "SupportGems row {} references unknown SkillGem row {sg_row}",
                r.row
            )
        })?;
        if effs.is_empty() {
            return Err(format!(
                "SupportGems row {} SkillGem row {sg_row} grants no effect",
                r.row
            ));
        }
        let mut resolved = Vec::with_capacity(v.family.len());
        for fam_row in v.family {
            let id = families
                .get(&fam_row)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    format!(
                        "SupportGems row {} references unknown or empty SupportGemFamily row {fam_row}",
                        r.row
                    )
                })?;
            resolved.push(id.clone());
        }
        for eff_id in effs {
            if !is_support_by_id
                .get(eff_id.as_str())
                .copied()
                .unwrap_or(false)
            {
                return Err(format!(
                    "SupportGems row {} attaches family to non-support effect `{eff_id}`",
                    r.row
                ));
            }
            let grant = grants.entry(eff_id.clone()).or_default();
            grant.families.extend(resolved.iter().cloned());
            grant.is_lineage |= v.is_lineage;
        }
    }
    for grant in grants.values_mut() {
        grant.families.sort();
        grant.families.dedup();
    }
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SkillGemLinkRow {
    base_skill_gem: Option<usize>,
    gem_colour: Option<u8>,
    base_item_type: Option<usize>,
    crafting_types: Vec<usize>,
    gem_effects: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct GemEffectLinkRow {
    name: String,
    support_text: String,
    granted_effect: Option<usize>,
    additional_granted_effects: Vec<usize>,
    gem_tags: Vec<usize>,
}

#[derive(Default)]
struct GemGrant {
    base_id: Option<String>,
    name: String,
    colour: u8,
    support_text: Option<String>,
    additional: Vec<String>,
    tags: Option<Vec<String>>,
    families: Vec<String>,
    crafting_types: Vec<u16>,
    is_lineage: bool,
    saw_gem: bool,
}

type GemEffectsCompiled = (
    BTreeMap<String, String>,
    BTreeMap<String, GemGrant>,
    BTreeMap<usize, Vec<String>>,
);

fn compile_gem_effects(
    facts: &Facts,
    gems: Option<&TableDoc<SkillGemLinkRow>>,
    bases: &BTreeMap<usize, &domains::BaseItemRow>,
    active: &BTreeMap<usize, ActiveSkillRow>,
    effects: &BTreeMap<usize, GrantedEffectRow>,
) -> Result<GemEffectsCompiled, String> {
    // Select the player grant for an active skill shared by several entities.
    let priority = |id: &str| {
        (
            id.ends_with("Player"),
            !id.starts_with("Unique"),
            !id.starts_with("Monster"),
            1024usize.saturating_sub(id.len()),
        )
    };
    let mut map = BTreeMap::<String, String>::new();
    for effect in effects.values() {
        let Some(a) = effect
            .active_skill
            .and_then(|k| active.get(&k))
            .filter(|a| !a.id.is_empty())
        else {
            continue;
        };
        if map
            .get(&a.id)
            .is_none_or(|id| priority(&effect.id) > priority(id))
        {
            map.insert(a.id.clone(), effect.id.clone());
        }
    }

    let mut grants = BTreeMap::<String, GemGrant>::new();
    let mut skill_gem_effects = BTreeMap::<usize, Vec<String>>::new();
    // SkillGems BaseItemType -> primary GrantedEffects.Id (covers every active & support gem).
    if let Some(gems) = gems
        && let Some(links) = facts.optional_json::<TableDoc<GemEffectLinkRow>>("GemEffects")?
    {
        let tags = facts.ids("GemTags")?;
        let mut by_row = BTreeMap::new();
        for row in links.rows {
            let Some(parent) = row.values.granted_effect.and_then(|fk| effects.get(&fk)) else {
                continue;
            };
            by_row.insert(row.row, (parent, row.values.name, row.values.support_text));
            let grant = grants.entry(parent.id.clone()).or_default();
            if !parent.is_support {
                let native = row
                    .values
                    .gem_tags
                    .iter()
                    .map(|id| tags.get(id).cloned().ok_or("unknown gem tag"))
                    .collect::<Result<Vec<_>, _>>()?;
                // A shared grant only proves tags common to all its variants.
                if let Some(known) = &mut grant.tags {
                    known.retain(|t| native.contains(t));
                } else {
                    grant.tags = Some(native);
                }
            }
            for child in row.values.additional_granted_effects {
                let id = &effects.get(&child).ok_or("unknown additional grant")?.id;
                if !grant.additional.contains(id) {
                    grant.additional.push(id.clone());
                }
            }
        }
        for r in &gems.rows {
            let gem = &r.values;
            let colour = gem.gem_colour.unwrap_or_default();
            let craft_types: Vec<u16> = gem
                .crafting_types
                .iter()
                .map(|&ct| u16::try_from(ct).map_err(|_| format!("invalid CraftingTypes {ct}")))
                .collect::<Result<_, _>>()?;
            let mut linked_ids = Vec::new();
            let base = gem.base_item_type.and_then(|k| bases.get(&k));
            for (effect, name, text) in gem.gem_effects.iter().filter_map(|k| by_row.get(k)) {
                let id = &effect.id;
                if !linked_ids.contains(id) {
                    linked_ids.push(id.clone());
                }
                let grant = grants.get_mut(id).unwrap();
                grant.saw_gem = true;
                grant.crafting_types.extend(&craft_types);
                let Some(base) = base else {
                    continue;
                };
                map.entry(base.id.clone()).or_insert_with(|| id.clone());
                if grant.base_id.is_some() && grant.colour != colour && effect.is_support {
                    return Err(format!("conflicting support gem colours for {id}"));
                }
                if grant.base_id.is_none() {
                    grant.base_id = Some(base.id.clone());
                    grant.name = if base.name.is_empty() {
                        name
                    } else {
                        &base.name
                    }
                    .clone();
                    grant.colour = colour;
                    grant.support_text = (!text.is_empty()).then(|| text.clone());
                }
            }
            skill_gem_effects.insert(r.row, linked_ids);
        }
        for grant in grants.values_mut() {
            grant.crafting_types.sort_unstable();
            grant.crafting_types.dedup();
        }
    }
    Ok((map, grants, skill_gem_effects))
}
