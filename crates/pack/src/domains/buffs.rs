//! Join native buff values to their granted stats, never to the optional input stat list.
use std::collections::{BTreeMap, BTreeSet};

use pobr_data_model::pack::BuffTemplate;
use serde::Deserialize;

use super::TableDoc;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Template {
    id: String,
    buff_definition: usize,
    #[serde(rename = "Buff_StatValues")]
    values: Vec<i32>,
    #[serde(rename = "Unknown0")]
    duration: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct BuffDefinitionRow {
    granted_stats: Vec<usize>,
    granted_flags: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct TacticianTotemBuffRow {
    active_skill: usize,
    buff_template: usize,
}

/// Official PoE2 player buff templates with clean native stat grants.
const PLAYER_BUFF_TEMPLATES: &[&str] = &[
    // Archons
    "ArchonElemental",
    "ArchonFire",
    "ArchonCold",
    "ArchonLightning",
    "ArchonNature",
    "ArchonUndeath",
    "ArchonOfChayula",
    // Ascendancy, keystone, and named player buffs
    "DeadeyeTailwind",
    "BloodthirstyGladiator",
    "SkilledGladiator",
    "GladiatorsProwess",
    "PuppetMaster",
    "Executioner",
    "OverflowingChalice",
    "DaressosDance",
    "FearIncarnate",
    "FearOverwhelming",
    "BonesBuff",
    "InstabilityBuff",
    "DivineStrikes",
    "DruidicProwess",
    "DisorderlyConduct",
    "Bedlam",
    "Finality",
    "LeviathanPlate",
    "RunicBinding",
    "RunicFury",
    "PrimalInspiration",
    "AscendancyBuffHornOnslaught",
    "AscendancyJadeHulkWarcry",
    "TimerotStack",
    "ReparationStack",
    "gemling_barrier_red",
    "gemling_barrier_blue",
    "gemling_barrier_green",
    "InternecineDrawCorruptedForm",
    "InternecineDrawCleansedForm",
    "IdleHands",
];

pub(super) fn resolve_buff_definition(
    label: &str,
    def: &BuffDefinitionRow,
    values: &[i32],
    stats: &BTreeMap<usize, (String, bool)>,
) -> Result<BTreeMap<String, i32>, String> {
    if def.granted_stats.len() != values.len() {
        return Err(format!("{label}: invalid buff values"));
    }
    let mut grants = BTreeMap::new();
    let flags = def.granted_flags.iter().map(|key| (key, 1));
    for (key, v) in def
        .granted_stats
        .iter()
        .zip(values.iter().copied())
        .chain(flags)
    {
        let (stat, _) = stats
            .get(key)
            .ok_or_else(|| format!("{label}: unknown buff stat {key}"))?;
        if stat == "buff_impl_stat" {
            return Err(format!("{label}: internal buff_impl_stat not supported"));
        }
        if v != 0 && grants.insert(stat.clone(), v).is_some() {
            return Err(format!("{label}: duplicate buff stat {stat}"));
        }
    }
    Ok(grants)
}

pub(crate) type CompiledBuffs = (BTreeMap<String, BuffTemplate>, BTreeMap<usize, String>);

pub(crate) fn player_buffs(
    facts: &crate::Facts,
    stats: &BTreeMap<usize, (String, bool)>,
    active_skills: &BTreeSet<usize>,
) -> Result<CompiledBuffs, String> {
    let defs: TableDoc<BuffDefinitionRow> = facts.json("BuffDefinitions")?;
    let templates: TableDoc<Template> = facts.json("BuffTemplates")?;
    let tactician: TableDoc<TacticianTotemBuffRow> = facts.json("TacticianTotemBuffs")?;
    let defs: BTreeMap<_, _> = defs.index(|v| v);

    let mut tactician_by_template: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut seen_tactician_skills = BTreeSet::new();
    for row in tactician.rows {
        let v = row.values;
        if !active_skills.contains(&v.active_skill) {
            return Err(format!(
                "TacticianTotemBuffs row {} references unknown ActiveSkill {}",
                row.row, v.active_skill
            ));
        }
        if !seen_tactician_skills.insert(v.active_skill) {
            return Err(format!(
                "duplicate TacticianTotemBuffs ActiveSkill {}",
                v.active_skill
            ));
        }
        tactician_by_template
            .entry(v.buff_template)
            .or_default()
            .push(v.active_skill);
    }

    let mut buffs = BTreeMap::new();
    let mut tactician_buffs = BTreeMap::new();
    for row in templates.rows {
        let row_idx = row.row;
        let Template {
            id,
            buff_definition,
            values,
            duration,
        } = row.values;
        let tactician_skills = tactician_by_template.remove(&row_idx);
        let include = tactician_skills.is_some()
            || id.starts_with("WildwoodEmpowerment")
            || PLAYER_BUFF_TEMPLATES.contains(&id.as_str());
        if !include {
            continue;
        }
        let def = defs
            .get(&buff_definition)
            .ok_or_else(|| format!("{id}: missing buff definition {buff_definition}"))?;
        if !duration.is_finite() || duration < 0. {
            return Err(format!("{id}: invalid buff values or duration"));
        }
        let grants = resolve_buff_definition(&id, def, &values, stats)?;
        if grants.is_empty() {
            return Err(format!("{id}: empty buff template grants"));
        }
        let buff = BuffTemplate {
            duration,
            stats: grants,
        };
        if buffs.insert(id.clone(), buff).is_some() {
            return Err(format!("duplicate buff template {id}"));
        }
        if let Some(skills) = tactician_skills {
            for active_skill in skills {
                tactician_buffs.insert(active_skill, id.clone());
            }
        }
    }
    if let Some((missing_row, _)) = tactician_by_template.into_iter().next() {
        return Err(format!(
            "TacticianTotemBuffs references unknown BuffTemplate {missing_row}"
        ));
    }
    Ok((buffs, tactician_buffs))
}
