use std::collections::{BTreeMap, BTreeSet};

use pobr_data_model::{
    ArmourProps, BaseItemRecord, ClassRecord, FlaskProps, ItemClassRecord, ItemGrantedSkill,
    MonsterLevelRecord, MonsterVarietyRecord, PassiveNodeRecord, SkillLevelRecord,
    UnlockConstraint, WeaponProps,
};
use serde::Deserialize;

use crate::{Facts, GrantedEffectRow, TableDoc};

type ClassOverrides = BTreeMap<String, BTreeMap<u32, u32>>;

mod augments;
mod buffs;
pub(crate) use augments::base_inputs;
pub(crate) use buffs::player_buffs;

pub(super) type CompiledPassives = (
    Vec<PassiveNodeRecord>,
    ClassOverrides,
    BTreeMap<String, ClassRecord>,
);

pub(super) fn compile_passives(
    facts: &Facts,
    ps_by_row: &BTreeMap<usize, PassiveSkillRow>,
) -> Result<CompiledPassives, String> {
    let asc_by_row = facts.ids("Ascendancy")?;
    let asc_names: BTreeMap<String, String> = facts
        .table::<AscendancyNameRow>("Ascendancy")?
        .rows
        .into_iter()
        .map(|r| (r.values.id, r.values.name))
        .collect();
    let passives_doc: PassivesJson = facts.json("Graph")?;
    let mut stats_by_def_row: BTreeMap<usize, Vec<(String, i32)>> = BTreeMap::new();
    for def in passives_doc.definitions {
        let stats = def
            .stats
            .into_iter()
            .filter_map(|s| s.value.map(|v| (s.stat.id, v)))
            .collect();
        stats_by_def_row.insert(def.definition.row, stats);
    }

    let asc_ids: BTreeSet<&str> = asc_by_row.values().map(String::as_str).collect();
    let mut node_positions = BTreeMap::new();
    let mut unlock_constraints: BTreeMap<u32, UnlockConstraint> = BTreeMap::new();
    let mut tree_flags: BTreeMap<u32, TreeNodeFlags> = BTreeMap::new();
    let mut class_starts: BTreeMap<usize, u32> = BTreeMap::new();
    let doc: OfficialTreeDoc = facts.json("Tree")?;
    for (id, node) in &doc.skill_overrides {
        if node.unlock_constraint.is_some()
            || node.is_blighted
            || node.multiple_choice_parent.is_some()
            || node.granted_passive_points != 0
            || node.passive_points_granted != 0
            || node.weapon_passive_points_granted != 0
        {
            return Err(format!(
                "unexpected tree constraint or point delta on skill override {id}"
            ));
        }
        if node.is_free {
            tree_flags.entry(*id).or_default().is_free = true;
        }
    }
    for (k, node) in &doc.nodes {
        if let Ok(gid) = k.parse::<u32>() {
            if let (Some(x), Some(y)) = (node.x, node.y) {
                node_positions.insert(gid, (x.round() as i32, y.round() as i32));
            }
            for &idx in &node.class_start_index {
                class_starts
                    .insert(idx, gid)
                    .is_none()
                    .ok_or("duplicate class start")?;
            }
            if node.granted_passive_points != 0 && node.passive_points_granted != 0 {
                return Err(format!("conflicting passive point grants on passive {gid}"));
            }
            let granted_passive_points = node.granted_passive_points + node.passive_points_granted;
            if node.is_blighted
                || node.is_free
                || node.multiple_choice_parent.is_some()
                || granted_passive_points != 0
                || node.weapon_passive_points_granted != 0
            {
                tree_flags.insert(
                    gid,
                    TreeNodeFlags {
                        is_blighted: node.is_blighted,
                        is_free: node.is_free,
                        multiple_choice_parent: node.multiple_choice_parent,
                        granted_passive_points,
                        weapon_passive_points: node.weapon_passive_points_granted,
                    },
                );
            }
            if let Some(mut uc) = node.unlock_constraint.clone() {
                if let Some(asc) = uc.ascendancy.as_deref()
                    && (asc.is_empty() || !asc_ids.contains(asc))
                {
                    return Err(format!(
                        "unknown unlockConstraint ascendancy `{asc}` on passive {gid}"
                    ));
                }
                uc.nodes.sort_unstable();
                uc.nodes.dedup();
                if uc.ascendancy.is_none() && uc.nodes.is_empty() {
                    return Err(format!("empty unlockConstraint on passive {gid}"));
                }
                unlock_constraints.insert(gid, uc);
            }
        } else if node.unlock_constraint.is_some() {
            return Err(format!(
                "skipped tree node {k} carries unexpected unlockConstraint"
            ));
        }
    }

    let mut out = Vec::with_capacity(passives_doc.default_graph_instances.len());
    let mut graph_ids = BTreeSet::new();
    let mut push = |gid, row, connections| -> Result<(), String> {
        let ps = ps_by_row
            .get(&row)
            .ok_or_else(|| format!("unknown definition for passive {gid}"))?;
        let ascendancy = ps
            .ascendancy
            .map(|r| {
                asc_by_row
                    .get(&r)
                    .cloned()
                    .ok_or_else(|| format!("Ascendancy missing row {r} for passive {}", ps.id))
            })
            .transpose()?;
        let flags = tree_flags.get(&gid).copied().unwrap_or_default();
        out.push(PassiveNodeRecord {
            graph_id: gid,
            id: ps.id.clone(),
            name: ps.name.clone(),
            is_keystone: ps.is_keystone,
            is_notable: ps.is_notable,
            is_jewel_socket: ps.is_jewel_socket,
            is_attribute: ps.is_attribute,
            is_quest_reward: ps.quest_flag.is_some(),
            ascendancy,
            unlock_constraint: None,
            is_blighted: flags.is_blighted,
            is_free: flags.is_free,
            multiple_choice_parent: flags.multiple_choice_parent,
            granted_passive_points: flags.granted_passive_points,
            weapon_passive_points: flags.weapon_passive_points,
            connections,
            stats: stats_by_def_row.get(&row).cloned().unwrap_or_default(),
            pos: node_positions.get(&gid).copied(),
        });
        Ok(())
    };
    for inst in passives_doc.default_graph_instances {
        graph_ids.insert(inst.graph_id).ok_or_else(|| {
            format!(
                "duplicate passive graph_id {} in passives.json",
                inst.graph_id
            )
        })?;
        push(inst.graph_id, inst.definition.row, inst.connections)?;
    }
    for (&row, ps) in ps_by_row {
        let Some(gid) = ps.graph_id.filter(|&g| g > 0) else {
            continue;
        };
        if ps.atlas_sub_tree.is_some()
            || ps.is_root_of_atlas_tree
            || ps.brequel_tree.is_some()
            || ps.id.to_ascii_lowercase().starts_with("atlas")
            || ps.name.starts_with("[DNT")
            || (stats_by_def_row.get(&row).is_none_or(Vec::is_empty)
                && ps.ascendancy.is_none()
                && !(ps.quest_flag.is_some() && ps.granted_skill.is_none()))
            || !graph_ids.insert(gid)
        {
            continue;
        }
        push(gid, row, Vec::new())?;
    }
    for node in &mut out {
        for &target in &node.connections {
            graph_ids.contains(&target).ok_or_else(|| {
                format!(
                    "dangling passive edge: graph_id {} -> unknown graph_id {target}",
                    node.graph_id
                )
            })?;
        }
        if let Some(parent) = node.multiple_choice_parent {
            graph_ids.contains(&parent).ok_or_else(|| {
                format!(
                    "multipleChoiceParent on passive {} references unknown graph_id {parent}",
                    node.graph_id
                )
            })?;
        }
        if let Some(uc) = unlock_constraints.remove(&node.graph_id) {
            for &req in &uc.nodes {
                graph_ids.contains(&req).ok_or_else(|| {
                    format!(
                        "unlockConstraint on passive {} references unknown graph_id {req}",
                        node.graph_id
                    )
                })?;
            }
            node.unlock_constraint = Some(uc);
        }
    }
    if let Some((gid, _)) = unlock_constraints.into_iter().next() {
        return Err(format!(
            "unlockConstraint on unknown passive graph_id {gid}"
        ));
    }
    let names = facts.table::<Character>("Characters")?.index(|v| v.name);
    let mut overrides = ClassOverrides::new();
    for row in passives_doc.class_overrides {
        let name = names
            .get(&row.character.row)
            .ok_or("unknown passive class")?;
        let (base, effect) = (row.base_graph_id, row.replacement_graph_id);
        (graph_ids.contains(&base)
            && graph_ids.contains(&effect)
            && overrides
                .entry(name.clone())
                .or_default()
                .insert(base, effect)
                .is_none())
        .ok_or_else(|| format!("invalid {name} passive replacement {base}/{effect}"))?;
    }
    let mut classes = BTreeMap::new();
    for (idx, class) in doc.classes.into_iter().enumerate() {
        if class.name.is_empty() || class.ascendancies.is_empty() {
            continue;
        }
        let start_node = class_starts
            .get(&idx)
            .copied()
            .filter(|gid| graph_ids.contains(gid));
        let ascendancies = class
            .ascendancies
            .into_iter()
            .filter_map(|a| {
                let id = a.id?;
                let display = asc_names.get(&id).map(String::as_str).or(a.name.as_deref());
                (!display.is_some_and(|n| n.starts_with("[DNT"))).then_some(id)
            })
            .collect();
        classes.insert(
            class.name,
            ClassRecord {
                base_str: class.base_str,
                base_dex: class.base_dex,
                base_int: class.base_int,
                start_node,
                ascendancies,
            },
        );
    }
    Ok((out, overrides, classes))
}

pub(super) type CompiledBases = (
    Vec<BaseItemRecord>,
    BTreeMap<u16, ItemClassRecord>,
    BTreeMap<String, ItemGrantedSkill>,
);

pub(super) fn compile_base_items(
    facts: &Facts,
    base_doc: TableDoc<BaseItemRow>,
    mod_ids_by_row: &BTreeMap<usize, String>,
    socketable_classes: &BTreeSet<u16>,
    skill_gem_effects: &BTreeMap<usize, Vec<String>>,
    stat_by_row: &BTreeMap<usize, (String, bool)>,
) -> Result<CompiledBases, String> {
    let tags_by_row = facts.ids("Tags")?;
    let two_hand_classes: BTreeSet<u16> = facts
        .table::<WieldableClassRow>("WieldableClasses")?
        .rows
        .into_iter()
        .filter_map(|r| r.values.two_weapon_slots.then_some(r.values.item_class?))
        .collect();
    let mut item_classes: BTreeMap<u16, ItemClassRecord> = BTreeMap::new();
    for r in facts.table::<ItemClassRow>("ItemClasses")?.rows {
        let v = r.values;
        if v.id.is_empty() {
            continue;
        }
        let idx = u16::try_from(r.row).map_err(|e| e.to_string())?;
        let two_handed = two_hand_classes.contains(&idx);
        let max_sockets = if !socketable_classes.contains(&idx) {
            0
        } else if v.id == "Body Armour" || two_handed {
            2
        } else {
            1
        };
        item_classes.insert(
            idx,
            ItemClassRecord {
                id: v.id,
                name: v.name,
                two_handed,
                max_sockets,
                flags: v.item_class_flags,
            },
        );
    }

    let weapon_doc = facts.table::<WeaponTypeRow>("WeaponTypes")?;
    let armour_doc = facts.table::<ArmourTypeRow>("ArmourTypes")?;
    let sh_doc = facts.table::<ShieldTypeRow>("ShieldTypes")?;
    let mut shield_blocks: BTreeMap<usize, i32> = BTreeMap::new();
    for r in sh_doc.rows {
        let Some(bt) = r.values.base_item_type else {
            return Err(format!(
                "ShieldTypes.json row {} missing BaseItemType",
                r.row
            ));
        };
        shield_blocks.insert(bt, r.values.block);
    }

    let mut weapons: BTreeMap<usize, WeaponProps> = BTreeMap::new();
    for r in weapon_doc.rows {
        let v = r.values;
        if let Some(bt) = v.base_item_type {
            weapons.insert(
                bt,
                WeaponProps {
                    damage_min: v.damage_min,
                    damage_max: v.damage_max,
                    crit_chance: v.crit_chance,
                    speed_ms: v.speed,
                    range_max: v.range_max,
                    weapon_class: v.weapon_class.unwrap_or(0),
                    reload_time_ms: v.reload_time,
                },
            );
        }
    }

    let mut armours: BTreeMap<usize, ArmourProps> = BTreeMap::new();
    for r in armour_doc.rows {
        let v = r.values;
        if let Some(bt) = v.base_item_type {
            armours.insert(
                bt,
                ArmourProps {
                    armour: v.armour,
                    evasion: v.evasion,
                    energy_shield: v.energy_shield,
                    ward: v.ward,
                    movement_speed_bp: v.movement_speed_bp,
                    block: shield_blocks.get(&bt).copied().unwrap_or(0),
                },
            );
        }
    }

    let mut attr_reqs: BTreeMap<usize, [u16; 3]> = BTreeMap::new();
    if let Some(req_doc) = facts.optional_json::<TableDoc<AttrReqRow>>("AttributeRequirements")? {
        for r in req_doc.rows {
            if let Some(bt) = r.values.base_item_type {
                let req = [r.values.req_str, r.values.req_dex, r.values.req_int];
                if req.iter().any(|&v| v > 0) {
                    attr_reqs.insert(bt, req);
                }
            }
        }
    }

    let base_ids_by_row: BTreeMap<usize, &str> = base_doc
        .rows
        .iter()
        .filter(|r| !r.values.id.is_empty())
        .map(|r| (r.row, r.values.id.as_str()))
        .collect();
    let mut granted_by_base: BTreeMap<usize, (Vec<String>, bool)> = BTreeMap::new();
    let mut item_granted_skills: BTreeMap<String, ItemGrantedSkill> = BTreeMap::new();
    for r in facts
        .table::<ItemInherentSkillRow>("ItemInherentSkills")?
        .rows
    {
        let v = r.values;
        let bt_row = v
            .base_item_type
            .ok_or_else(|| format!("ItemInherentSkills row {} missing BaseItemType", r.row))?;
        let &base_id = base_ids_by_row.get(&bt_row).ok_or_else(|| {
            format!(
                "ItemInherentSkills row {} references unknown BaseItemType row {bt_row}",
                r.row
            )
        })?;
        if v.skills_granted.is_empty() {
            return Err(format!(
                "ItemInherentSkills row {} ({base_id}) has empty SkillsGranted",
                r.row
            ));
        }
        let (base_grants, base_no_res) = granted_by_base
            .entry(bt_row)
            .or_insert_with(|| (Vec::new(), v.no_reservation));
        if *base_no_res != v.no_reservation {
            return Err(format!(
                "conflicting ItemInherentSkills.NoReservation on base `{base_id}`"
            ));
        }
        for sg_row in v.skills_granted {
            let effs = skill_gem_effects.get(&sg_row).ok_or_else(|| {
                format!(
                    "ItemInherentSkills row {} ({base_id}) references unknown SkillGem row {sg_row}",
                    r.row
                )
            })?;
            if effs.is_empty() {
                return Err(format!(
                    "ItemInherentSkills row {} ({base_id}) SkillGem row {sg_row} grants no effect",
                    r.row
                ));
            }
            for effect_id in effs {
                if !base_grants.contains(effect_id) {
                    base_grants.push(effect_id.clone());
                }
                let entry = item_granted_skills
                    .entry(effect_id.clone())
                    .or_insert_with(|| ItemGrantedSkill {
                        base_items: Vec::new(),
                        no_reservation: v.no_reservation,
                    });
                if entry.no_reservation != v.no_reservation {
                    return Err(format!(
                        "conflicting ItemInherentSkills.NoReservation for effect `{effect_id}`"
                    ));
                }
                entry.base_items.push(base_id.to_owned());
            }
        }
    }
    for grant in item_granted_skills.values_mut() {
        grant.base_items.sort();
        grant.base_items.dedup();
    }

    let mut flasks = compile_flasks(facts, &base_doc, stat_by_row)?;
    let mut out = Vec::with_capacity(base_doc.rows.len());
    for r in base_doc.rows {
        let v = r.values;
        if v.id.is_empty() {
            continue;
        }
        let mut implicit_mods = Vec::with_capacity(v.implicit_mods.len());
        for m in v.implicit_mods {
            let mod_id = mod_ids_by_row.get(&m).ok_or_else(|| {
                format!(
                    "BaseItemTypes.json row {} ({}) references unknown Mods row {m}",
                    r.row, v.id
                )
            })?;
            implicit_mods.push(mod_id.clone());
        }
        let mut tags = Vec::with_capacity(v.tags.len());
        for tag_fk in v.tags {
            let tag = tags_by_row.get(&tag_fk).ok_or_else(|| {
                format!(
                    "BaseItemTypes.json row {} ({}) references unknown Tags row {tag_fk}",
                    r.row, v.id
                )
            })?;
            if !tags.contains(tag) {
                tags.push(tag.clone());
            }
        }
        let has_tag = |name: &str| tags.iter().any(|t| t == name);
        let hidden = has_tag("runeforged")
            || has_tag("demigods")
            || (has_tag("not_for_sale") && !has_tag("jewel"))
            || v.id.contains("Unique")
            || v.id.contains("Verisium");
        let item_class = v.item_class.unwrap_or(0);
        let max_sockets = item_classes.get(&item_class).map_or(0, |c| c.max_sockets);
        let [req_str, req_dex, req_int] = attr_reqs.get(&r.row).copied().unwrap_or_default();
        let (granted_skills, no_reservation_grants) =
            granted_by_base.remove(&r.row).unwrap_or_default();
        let (flask, flask_buff_stats) = match flasks.remove(&r.row) {
            Some((props, stats)) => (Some(props), stats),
            None => (None, Vec::new()),
        };
        out.push(BaseItemRecord {
            id: v.id,
            name: v.name,
            item_class,
            drop_level: v.drop_level.unwrap_or(0),
            implicit_mods,
            tags,
            weapon: weapons.get(&r.row).copied(),
            armour: armours.get(&r.row).copied(),
            flask,
            flask_buff_stats,
            req_str,
            req_dex,
            req_int,
            hidden,
            max_sockets,
            granted_skills,
            no_reservation_grants,
        });
    }
    Ok((out, item_classes, item_granted_skills))
}

type CompiledFlasks = BTreeMap<usize, (FlaskProps, Vec<(String, i32)>)>;

fn compile_flasks(
    facts: &Facts,
    bases: &TableDoc<BaseItemRow>,
    stat_by_row: &BTreeMap<usize, (String, bool)>,
) -> Result<CompiledFlasks, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Charges {
        base_item_types_key: String,
        max_charges: u16,
        per_charge: u16,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Flask {
        base_item_type: usize,
        recovery_time: u16,
        life_per_use: u16,
        mana_per_use: u16,
        #[serde(default)]
        utility_buff: Vec<usize>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct UtilityBuffRow {
        buff_definition: usize,
        stat_values: Vec<i32>,
    }
    let charges = facts.table::<Charges>("ComponentCharges")?;
    let flasks = facts.table::<Flask>("Flasks")?;
    let utility_buffs: BTreeMap<_, _> = facts
        .table::<UtilityBuffRow>("UtilityFlaskBuffs")?
        .index(|v| v);
    let buff_defs: BTreeMap<_, _> = facts
        .table::<buffs::BuffDefinitionRow>("BuffDefinitions")?
        .index(|v| v);
    let mut by_id = BTreeMap::new();
    for row in charges.rows {
        let c = row.values;
        if c.max_charges == 0
            || c.per_charge == 0
            || by_id
                .insert(c.base_item_types_key, (c.max_charges, c.per_charge))
                .is_some()
        {
            return Err(format!(
                "invalid or duplicate ComponentCharges row {}",
                row.row
            ));
        }
    }
    let mut out = BTreeMap::new();
    for row in flasks.rows {
        let f = row.values;
        let base = bases
            .rows
            .iter()
            .find(|r| r.row == f.base_item_type)
            .ok_or_else(|| format!("unknown base in Flasks row {}", row.row))?;
        let (max_charges, charges_used) = by_id
            .remove(&base.values.id)
            .ok_or_else(|| format!("missing or duplicate charges for {}", base.values.id))?;
        if f.recovery_time == 0 {
            return Err(format!("invalid duration for {}", base.values.id));
        }
        let mut buff_stats = BTreeMap::new();
        for buff_row in f.utility_buff {
            let ub = utility_buffs.get(&buff_row).ok_or_else(|| {
                format!(
                    "Flasks row {} ({}) references unknown UtilityFlaskBuffs row {buff_row}",
                    row.row, base.values.id
                )
            })?;
            let def = buff_defs.get(&ub.buff_definition).ok_or_else(|| {
                format!(
                    "UtilityFlaskBuffs row {buff_row} ({}) references unknown BuffDefinition {}",
                    base.values.id, ub.buff_definition
                )
            })?;
            let grants = buffs::resolve_buff_definition(
                &format!("{} UtilityFlaskBuffs[{buff_row}]", base.values.id),
                def,
                &ub.stat_values,
                stat_by_row,
            )?;
            for (stat, val) in grants {
                if buff_stats.insert(stat.clone(), val).is_some() {
                    return Err(format!(
                        "{}: duplicate utility flask buff stat {stat}",
                        base.values.id
                    ));
                }
            }
        }
        if f.life_per_use == 0 && f.mana_per_use == 0 && buff_stats.is_empty() {
            return Err(format!("missing charm utility buff for {}", base.values.id));
        }
        out.insert(
            base.row,
            (
                FlaskProps {
                    max_charges,
                    charges_used,
                    duration_ms: u32::from(f.recovery_time) * 100,
                    life: f.life_per_use,
                    mana: f.mana_per_use,
                },
                buff_stats.into_iter().collect(),
            ),
        );
    }
    Ok(out)
}

pub(super) fn compile_skill_levels(
    facts: &Facts,
    effects: &BTreeMap<usize, GrantedEffectRow>,
    stat_by_row: &BTreeMap<usize, (String, bool)>,
) -> Result<Vec<SkillLevelRecord>, String> {
    let costs = facts.ids("CostTypes")?;
    let sspl_doc = facts.table::<SsplRow>("GrantedEffectStatSetsPerLevel")?;

    // Index stat-set-per-level scaling by (stat_set_row, effect_row, gem_level)
    // so each effect joins strictly to its primary & additional GrantedEffects.StatSets.
    let mut sspl_map = BTreeMap::new();
    for r in sspl_doc.rows {
        let v = r.values;
        let row = r.row;
        let mut level_stats = Vec::new();
        for (field, values_field, stats, values) in [
            (
                "FloatStats",
                "BaseResolvedValues",
                v.float_stats,
                v.base_resolved_values,
            ),
            (
                "AdditionalStats",
                "AdditionalStatsValues",
                v.additional_stats,
                v.additional_stats_values,
            ),
        ] {
            if stats.len() != values.len() {
                return Err(format!(
                    "GrantedEffectStatSetsPerLevel.json row {row} has mismatched {field} ({}) vs {values_field} ({})",
                    stats.len(),
                    values.len()
                ));
            }
            for (key, value) in stats.into_iter().zip(values) {
                let (id, _) = stat_by_row.get(&key).ok_or_else(|| {
                    format!("GrantedEffectStatSetsPerLevel.json row {row} references unknown {field} row {key}")
                })?;
                level_stats.push((id, value));
            }
        }
        let missing = |field: &str| {
            format!("GrantedEffectStatSetsPerLevel.json row {row} is missing {field}")
        };
        let stat_set = v.stat_set.ok_or_else(|| missing("StatSet"))?;
        let level = v.gem_level.ok_or_else(|| missing("GemLevel"))?;
        let scaling = (
            v.base_multiplier,
            v.attack_crit_chance,
            v.spell_crit_chance,
            level_stats,
        );
        let entries = std::iter::repeat_n(scaling, v.granted_effects.len());
        for (ge_row, entry) in v.granted_effects.into_iter().zip(entries) {
            let prev = sspl_map.insert((stat_set, ge_row, level), entry);
            prev.is_none().ok_or_else(|| {
                format!(
                    "duplicate GrantedEffectStatSetsPerLevel key (StatSet={stat_set}, GrantedEffect={ge_row}, GemLevel={level})"
                )
            })?;
        }
    }

    let levels = facts.table::<GeplRow>("GrantedEffectsPerLevel")?;
    let mut seen_keys = BTreeSet::new();
    let mut out = Vec::with_capacity(levels.rows.len());
    for r in levels.rows {
        let v = r.values;
        let (Some(ge_row), Some(level)) = (v.granted_effect, v.level) else {
            return Err(format!(
                "GrantedEffectsPerLevel.json row {} missing GrantedEffect or Level",
                r.row
            ));
        };
        let effect = effects.get(&ge_row).ok_or_else(|| {
            format!(
                "GrantedEffectsPerLevel.json row {} references unknown GrantedEffect row {ge_row}",
                r.row
            )
        })?;
        let effect_id = &effect.id;
        if effect.cost_types.len() != v.cost_amounts.len() {
            return Err(format!(
                "CostTypes and CostAmounts differ for {effect_id} level {level}"
            ));
        }
        let mut base_mana_cost = 0;
        let mut other_costs = Vec::new();
        for (ty, amount) in effect.cost_types.iter().zip(v.cost_amounts) {
            let id = costs
                .get(ty)
                .ok_or_else(|| format!("{effect_id} references unknown CostTypes row {ty}"))?;
            if id == "Mana" {
                base_mana_cost = amount;
            } else if amount != 0 {
                other_costs.push((id.clone(), amount));
            }
        }
        // Every level has a primary row. Additional sets require their own level stats.
        for (set_index, sr) in effect.sets() {
            let vals = sr.and_then(|sr| sspl_map.get(&(sr, ge_row, level)));
            if set_index != 0 && vals.is_none() {
                continue;
            }
            if !seen_keys.insert((effect_id, set_index, level)) {
                return Err(format!(
                    "duplicate skill_level ({effect_id}, set={set_index}, {level})"
                ));
            }
            out.push(SkillLevelRecord {
                effect_id: effect_id.clone(),
                set_index,
                level,
                attack_speed_multiplier: v.attack_speed_multiplier,
                attack_time_ms: v.attack_time,
                added_attack_time_ms: v.unknown6,
                cast_time_ms: effect.cast_time,
                cooldown_ms: v.cooldown,
                stored_uses: v.stored_uses,
                cost_multiplier: v.cost_multiplier,
                base_mana_cost,
                other_costs: other_costs.clone(),
                spirit_reservation: v.reservation,
                reservation_multiplier: v.reservation_multiplier,
                base_multiplier: vals.map(|t| t.0),
                attack_crit_chance: vals.map(|t| t.1),
                spell_crit_chance: vals.map(|t| t.2),
                level_stats: vals.map_or_default(|t| {
                    t.3.iter().map(|&(id, value)| (id.clone(), value)).collect()
                }),
            });
        }
    }
    Ok(out)
}

pub(super) fn compile_monster_levels(facts: &Facts) -> Result<Vec<MonsterLevelRecord>, String> {
    let doc = facts.table::<MonsterStatRow>("DefaultMonsterStats")?;
    let mut seen_levels = BTreeSet::new();
    let mut out = Vec::with_capacity(doc.rows.len());
    for r in doc.rows {
        let v = r.values;
        let level = v.display_level.parse::<u16>().map_err(|_| {
            format!(
                "DefaultMonsterStats.json row {} has invalid DisplayLevel '{}'",
                r.row, v.display_level
            )
        })?;
        seen_levels.insert(level).ok_or_else(|| {
            format!("duplicate monster level {level} in DefaultMonsterStats.json")
        })?;
        let leech_resistance = [v.leech_resistance, v.rare_unique_leech_resistance];
        if leech_resistance.iter().any(|&bp| bp > 10000) {
            return Err(format!(
                "invalid leech resistance for monster level {level}"
            ));
        }
        out.push(MonsterLevelRecord {
            level,
            leech_resistance,
            life: v.monster_life,
            ally_life: v.ally_life,
            armour: v.armour,
            evasion: v.evasion,
            accuracy: v.accuracy,
            damage: v.damage,
            minion_damage: v.minion_damage,
            ailment_threshold: v.ailment_threshold,
        });
    }
    Ok(out)
}

pub(super) fn compile_monster_varieties(
    facts: &Facts,
    effects: &BTreeMap<usize, GrantedEffectRow>,
) -> Result<Vec<MonsterVarietyRecord>, String> {
    let res_by_row = facts
        .table::<MonsterResRow>("MonsterResistances")?
        .index(|r| {
            [r.fire1, r.cold1, r.lightning1, r.chaos1]
                .map(|values| values.first().copied().unwrap_or(0))
        });
    let type_doc = facts.table::<MonsterTypeRow>("MonsterTypes")?;
    let mut by_type = BTreeMap::new();
    for row in type_doc.rows {
        let mut resists = [0i32; 4];
        for id in row.values.monster_resistances {
            let grants = res_by_row
                .get(&id)
                .ok_or_else(|| format!("unknown MonsterResistances row {id}"))?;
            for (res, bonus) in resists.iter_mut().zip(grants) {
                *res = res
                    .checked_add(*bonus)
                    .ok_or("monster resistance overflow")?;
            }
        }
        by_type.insert(
            row.row,
            (resists, row.values.base_damage_ignores_attack_speed),
        );
    }
    let var_doc = facts.table::<MonsterVarietyRow>("MonsterVarieties")?;
    let mut out = Vec::with_capacity(var_doc.rows.len());
    for r in var_doc.rows {
        let v = r.values;
        if v.id.is_empty() {
            continue;
        }
        let mut granted_effects = Vec::with_capacity(v.granted_effects.len());
        for ge in v.granted_effects {
            let effect = effects.get(&ge).ok_or_else(|| {
                format!(
                    "MonsterVarieties.json row {} ({}) references unknown GrantedEffect row {ge}",
                    r.row, v.id
                )
            })?;
            granted_effects.push(effect.id.clone());
        }
        let &(resists, base_damage_ignores_attack_speed) = v
            .monster_type
            .and_then(|id| by_type.get(&id))
            .ok_or_else(|| format!("unknown MonsterType for {}", v.id))?;
        let experience = u32::try_from(v.experience_multiplier)
            .ok()
            .and_then(std::num::NonZeroU32::new)
            .ok_or_else(|| format!("invalid ExperienceMultiplier for {}", v.id))?;
        out.push(MonsterVarietyRecord {
            experience_mult: Some(experience),
            id: v.id,
            name: v.name,
            damage_mult: v.damage_multiplier,
            life_mult: v.life_multiplier,
            attack_speed_ms: v.attack_speed,
            base_damage_ignores_attack_speed,
            attack_crit_bp: (v.attack_crit * 10_000.0).round() as i32,
            granted_effects,
            resists,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

pub(super) fn compile_minion_level_scaling(facts: &Facts) -> Result<Vec<(u16, u16)>, String> {
    Ok(facts
        .table::<MinionScalingRow>("MinionGemLevelScaling")?
        .rows
        .into_iter()
        .map(|r| (r.values.gem_level, r.values.minion_level))
        .collect())
}

#[derive(Deserialize)]
struct ClassOverride {
    character: RowRef,
    base_graph_id: u32,
    replacement_graph_id: u32,
}

#[derive(Deserialize)]
struct Character {
    #[serde(rename = "Name")]
    name: String,
}

#[derive(Deserialize)]
struct PassivesJson {
    class_overrides: Vec<ClassOverride>,
    default_graph_instances: Vec<PassiveGraphInstance>,
    definitions: Vec<PassiveDefinitionEntry>,
}

#[derive(Deserialize)]
struct PassiveGraphInstance {
    graph_id: u32,
    definition: RowRef,
    #[serde(default)]
    connections: Vec<u32>,
}

#[derive(Deserialize)]
struct PassiveDefinitionEntry {
    definition: RowRef,
    #[serde(default)]
    stats: Vec<PassiveStatEntry>,
}

#[derive(Deserialize)]
struct RowRef {
    row: usize,
}

#[derive(Deserialize)]
struct PassiveStatEntry {
    stat: StatIdRef,
    value: Option<i32>,
}

#[derive(Deserialize)]
struct StatIdRef {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct PassiveSkillRow {
    #[serde(rename = "Icon_DDSFile", default)]
    pub icon_dds: String,
    #[serde(default)]
    pub is_attribute: bool,
    pub id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    pub is_keystone: bool,
    #[serde(default)]
    pub is_notable: bool,
    #[serde(default)]
    pub is_jewel_socket: bool,
    ascendancy: Option<usize>,
    #[serde(rename = "PassiveSkillGraphId")]
    pub graph_id: Option<u32>,
    atlas_sub_tree: Option<usize>,
    #[serde(default)]
    is_root_of_atlas_tree: bool,
    brequel_tree: Option<serde_json::Value>,
    quest_flag: Option<usize>,
    pub granted_skill: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct BaseItemRow {
    pub id: String,
    #[serde(default)]
    pub name: String,
    item_class: Option<u16>,
    drop_level: Option<u16>,
    #[serde(rename = "Implicit_Mods", default)]
    implicit_mods: Vec<usize>,
    #[serde(default)]
    tags: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ItemClassRow {
    id: String,
    name: String,
    item_class_flags: Vec<u16>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WieldableClassRow {
    item_class: Option<u16>,
    two_weapon_slots: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ItemInherentSkillRow {
    base_item_type: Option<usize>,
    skills_granted: Vec<usize>,
    no_reservation: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WeaponTypeRow {
    base_item_type: Option<usize>,
    damage_min: i32,
    damage_max: i32,
    crit_chance: i32,
    speed: i32,
    range_max: i32,
    reload_time: i32,
    weapon_class: Option<u16>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ShieldTypeRow {
    base_item_type: Option<usize>,
    block: i32,
}

#[derive(Default, Clone, Copy)]
struct TreeNodeFlags {
    is_blighted: bool,
    is_free: bool,
    multiple_choice_parent: Option<u32>,
    granted_passive_points: i16,
    weapon_passive_points: i16,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct AscendancyNameRow {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct OfficialTreeClass {
    name: String,
    #[serde(default)]
    base_str: i32,
    #[serde(default)]
    base_dex: i32,
    #[serde(default)]
    base_int: i32,
    #[serde(default)]
    ascendancies: Vec<OfficialTreeAsc>,
}

#[derive(Deserialize)]
struct OfficialTreeAsc {
    id: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct OfficialTreeDoc {
    #[serde(default)]
    classes: Vec<OfficialTreeClass>,
    #[serde(default)]
    nodes: BTreeMap<String, OfficialTreeNode>,
    #[serde(default, rename = "skillOverrides")]
    skill_overrides: BTreeMap<u32, OfficialTreeNode>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct OfficialTreeNode {
    x: Option<f64>,
    y: Option<f64>,
    class_start_index: Vec<usize>,
    unlock_constraint: Option<UnlockConstraint>,
    is_blighted: bool,
    is_free: bool,
    multiple_choice_parent: Option<u32>,
    granted_passive_points: i16,
    passive_points_granted: i16,
    weapon_passive_points_granted: i16,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct AttrReqRow {
    base_item_type: Option<usize>,
    req_str: u16,
    req_dex: u16,
    req_int: u16,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ArmourTypeRow {
    base_item_type: Option<usize>,
    armour: i32,
    evasion: i32,
    energy_shield: i32,
    ward: i32,
    #[serde(rename = "IncreasedMovementSpeed")]
    movement_speed_bp: i32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct GeplRow {
    granted_effect: Option<usize>,
    level: Option<u16>,
    attack_speed_multiplier: i32,
    attack_time: i32,
    unknown6: i32,
    cooldown: i32,
    stored_uses: u16,
    cost_multiplier: i32,
    cost_amounts: Vec<i32>,
    reservation: i32,
    reservation_multiplier: i32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SsplRow {
    stat_set: Option<usize>,
    granted_effects: Vec<usize>,
    gem_level: Option<u16>,
    base_multiplier: i32,
    attack_crit_chance: i32,
    spell_crit_chance: i32,
    float_stats: Vec<usize>,
    base_resolved_values: Vec<i32>,
    additional_stats: Vec<usize>,
    additional_stats_values: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MonsterStatRow {
    display_level: String,
    leech_resistance: u16,
    rare_unique_leech_resistance: u16,
    monster_life: i32,
    ally_life: i32,
    armour: i32,
    evasion: i32,
    accuracy: i32,
    damage: f64,
    minion_damage: f64,
    ailment_threshold: i32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct MonsterResRow {
    fire1: Vec<i32>,
    cold1: Vec<i32>,
    lightning1: Vec<i32>,
    chaos1: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MonsterTypeRow {
    base_damage_ignores_attack_speed: bool,
    #[serde(default)]
    monster_resistances: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct MonsterVarietyRow {
    id: String,
    name: String,
    monster_type: Option<usize>,
    experience_multiplier: i32,
    damage_multiplier: i32,
    life_multiplier: i32,
    attack_speed: i32,
    attack_crit: f64,
    granted_effects: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct MinionScalingRow {
    gem_level: u16,
    minion_level: u16,
}
