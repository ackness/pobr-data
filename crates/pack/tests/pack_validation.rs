//! Regression tests for `pobr-pack` fail-closed validation (Codex #18):
//! mismatched `GrantedEffectQualityStats` lengths and invalid `MonsterVarieties.GrantedEffects` FKs
//! must abort compilation with explicit row diagnostics rather than silently truncating or shifting indices.

use serde_json::{Value, json};

fn inputs(overrides: &[(&str, &str)]) -> Vec<u8> {
    let mut tables = json!({
        "Stats":{"rows":[{"_row":0,"values":{"Id":"base_maximum_life","IsLocal":false}}]},
        "Descriptions":{"files":{}},
        "Graph":{"class_overrides":[],"default_graph_instances":[],"definitions":[]},
        "Tree":{"skillOverrides":{}}
    });
    let layouts: Value = serde_json::from_str(include_str!("../../../inputs/layout.json")).unwrap();
    for name in layouts.as_object().unwrap().keys() {
        if tables.get(name).is_none() {
            tables[name] = json!({"rows":[]});
        }
    }
    for &(k, v) in overrides {
        tables[k] = serde_json::from_str(v).unwrap();
    }
    serde_json::to_vec(&json!({"game_patch":"1.0.1.2.2","tables":tables})).unwrap()
}

#[track_caller]
fn reject(overrides: &[(&str, &str)], tag: &str, expected: &[&str]) {
    let error = pobr_pack::compile(&inputs(overrides)).unwrap_err();
    assert!(
        expected.iter().all(|s| error.contains(s)),
        "{tag}: expected {expected:?}, got {error}"
    );
}

fn game_constants() -> String {
    let constants =
        serde_json::to_value(pobr_data_model::pack_domains::GameConstants::default()).unwrap();
    let rows: Vec<_> = constants
        .as_object()
        .unwrap()
        .keys()
        .enumerate()
        .map(|(i, id)| json!({"_row":i,"values":{"Id":id,"Value":1,"Divisor":1}}))
        .collect();
    json!({"rows":rows}).to_string()
}

#[test]
fn variant_ascendancy_uses_the_original_graph_and_verified_alternate_effect() {
    let constants = game_constants();
    let mut tree = json!({
        "classes":[{"name":"Witch","ascendancies":[
            {"id":"A","overridePairs":[]}, {"id":"B","overridePairs":{"1":2}}
        ]}],
        "nodes":{"1":{"id":"Original","ascendancyId":"A","x":100,"y":1}},
        "skillOverrides":{"2":{"id":"Alt","name":"Life","stats":["+10 Life"]}}
    });
    let data = |tree: &str| {
        inputs(&[
            ("GameConstants", &constants),
            ("Tree", tree),
            (
                "Ascendancy",
                r#"{"rows":[{"_row":0,"values":{"Id":"A","Name":"Base"}}]}"#,
            ),
            (
                "PassiveSkills",
                r#"{"rows":[
            {"_row":0,"values":{"Id":"Original","Ascendancy":0}},
            {"_row":1,"values":{"Id":"Alt"}}
        ]}"#,
            ),
            (
                "Graph",
                r#"{"class_overrides":[],"definitions":[],"default_graph_instances":[
            {"graph_id":1,"definition":{"row":0}},{"graph_id":2,"definition":{"row":1}}
        ]}"#,
            ),
        ])
    };
    let (_, _, catalog) = pobr_pack::compile(&data(&tree.to_string())).unwrap();
    assert_eq!(catalog.passives.len(), 1);
    let asc = &catalog.classes[0].ascendancies;
    assert!(asc[0].variant.is_none());
    let variant = asc[1].variant.as_ref().unwrap();
    assert_eq!(variant.base, "A");
    let (id, effect) = &variant.overrides[&1];
    assert_eq!((*id, effect.key.as_str()), (2, "Alt"));
    tree["skillOverrides"]["2"]["id"] = json!("Wrong");
    let error = pobr_pack::compile(&data(&tree.to_string())).unwrap_err();
    assert!(
        error.contains("invalid B ascendancy replacement 1/2"),
        "{error}"
    );
}

#[test]
fn ui_stat_sets_keep_native_indices_across_hidden_labels() {
    let constants = game_constants();
    let active = r#"{"rows":[{"_row":2,"values":{"Id":"Skill","DisplayedName":"Skill"}}]}"#;
    let effects = r#"{"rows":[
        {"_row":0,"values":{"Id":"Test","ActiveSkill":2,"Unknown6":0,"StatSet":9,"AdditionalStatSets":[4,8]}}
    ]}"#;
    let sets = r#"{"rows":[
        {"_row":4,"values":{"Id":"HiddenPart","Label":0}},
        {"_row":8,"values":{"Id":"SecondHit","Label":5}},
        {"_row":9,"values":{"Id":"FirstHit","Label":null}}
    ]}"#;
    let labels = r#"{"rows":[
        {"_row":5,"values":{"Id":"Explosion","Text":"Explosion","Flag0":true}},
        {"_row":0,"values":{"Id":"Hidden","Text":"Hidden","Flag0":false}}
    ]}"#;
    let source = inputs(&[
        ("GameConstants", &constants),
        ("ActiveSkills", active),
        ("GrantedEffects", effects),
        ("GrantedEffectStatSets", sets),
        ("GrantedEffectLabels", labels),
    ]);
    let (pack, _, catalog) = pobr_pack::compile(&source).unwrap();
    assert_eq!(pack.skill_sets.len(), 3);
    assert_eq!(
        json!(catalog.skills[0])["stat_sets"],
        json!([{"index":0,"set_id":"FirstHit"},{"index":2,"set_id":"SecondHit","label":"Explosion"}])
    );
}

#[test]
fn transformed_gems_use_native_rows_and_keep_monster_experience() {
    let constants = game_constants();
    let source = |parent, experience| {
        inputs(&[
        ("GameConstants", &constants),
        ("MonsterTypes", r#"{"rows":[{"_row":7,"values":{"BaseDamageIgnoresAttackSpeed":false}}]}"#),
        ("MonsterVarieties", &json!({"rows":[{"_row":3,"values":{"Id":"Monster","MonsterType":7,"ExperienceMultiplier":experience}}]}).to_string()),
        ("GrantedEffects", r#"{"rows":[
            {"_row":9,"values":{"Id":"Capture","StatSet":0,"Unknown6":0}},
            {"_row":8,"values":{"Id":"Transformed","StatSet":1,"Unknown6":0}}
        ]}"#),
        ("GrantedEffectStatSets", r#"{"rows":[{"_row":0,"values":{"Id":"A"}},{"_row":1,"values":{"Id":"B"}}]}"#),
        ("GemEffects", r#"{"rows":[{"_row":5,"values":{"GrantedEffect":8}},{"_row":6,"values":{"GrantedEffect":9}}]}"#),
        ("SkillGems", &json!({"rows":[
            {"_row":20,"values":{"GemEffects":[5],"BaseSkillGem":parent}},
            {"_row":40,"values":{"GemEffects":[6]}}
        ]}).to_string()),
    ])
    };
    let (pack, _, _) = pobr_pack::compile(&source(40, 115)).unwrap();
    assert_eq!(pack.base_skill_effects["Transformed"], "Capture");
    assert_eq!(
        pack.monster_varieties[0].experience_mult.unwrap().get(),
        115
    );
    let read = |value: &Value| {
        pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(value).unwrap())
    };
    let mut doc = json!(pack);
    assert_eq!(read(&doc).unwrap(), pack);
    let links = doc["base_skill_effects"].take();
    for invalid in [
        json!({"Transformed":"Missing"}),
        json!({"Capture":"Transformed","Transformed":"Capture"}),
    ] {
        doc["base_skill_effects"] = invalid;
        assert!(read(&doc).is_err());
    }
    doc.as_object_mut().unwrap().remove("base_skill_effects");
    assert!(read(&doc).is_err());
    doc["monster_varieties"][0]
        .as_object_mut()
        .unwrap()
        .remove("experience_mult");
    assert!(read(&doc).is_ok());
    doc["base_skill_effects"] = links;
    assert!(read(&doc).is_err());
    for (parent, experience, error) in [
        (0, 115, "BaseSkillGem"),
        (20, 115, "BaseSkillGem"),
        (40, 0, "ExperienceMultiplier"),
    ] {
        assert!(
            pobr_pack::compile(&source(parent, experience))
                .unwrap_err()
                .contains(error)
        );
    }
}

#[test]
fn rejects_mismatched_quality_stats_and_unknown_monster_granted_effect_fk() {
    reject(
        &[(
            "GrantedEffectQualityStats",
            r#"{"rows":[{"_row":7,"values":{"GrantedEffect":0,"Stats":[0,1],"StatsValuesPermille":[500],"StatSetIndexes":[]}}]}"#,
        )],
        "qual_len",
        &["row 7", "mismatched"],
    );

    reject(
        &[(
            "MonsterVarieties",
            r#"{"rows":[{"_row":42,"values":{"Id":"Metadata/Monsters/Broken","Name":"Broken","MonsterTypesKey":0,"LifeMultiplier":100,"DamageMultiplier":100,"AttackSpeed":1000,"CriticalStrikeChance":500,"GrantedEffects":[999]}}]}"#,
        )],
        "mon_fk",
        &["row 42", "999"],
    );

    // Missing GemLevel must not bypass validation of paired arrays.
    for (tag, row, expected) in [
        (
            "float_len",
            r#"{"rows":[{"_row":11,"values":{"StatSet":0,"GemLevel":1,"FloatStats":[0,0],"BaseResolvedValues":[100]}}]}"#,
            ["row 11", "mismatched"],
        ),
        (
            "sspl_no_lvl_bad_len",
            r#"{"rows":[{"_row":11,"values":{"StatSet":0,"FloatStats":[0,0],"BaseResolvedValues":[100]}}]}"#,
            ["row 11", "mismatched"],
        ),
        (
            "sspl_no_lvl",
            r#"{"rows":[{"_row":12,"values":{"StatSet":0}}]}"#,
            ["row 12", "missing GemLevel"],
        ),
    ] {
        reject(
            &[
                (
                    "GrantedEffects",
                    r#"{"rows":[{"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"Unknown6":0,"StatSet":0}}]}"#,
                ),
                (
                    "GrantedEffectStatSets",
                    r#"{"rows":[{"_row":0,"values":{"Id":"TestSet"}}]}"#,
                ),
                ("GrantedEffectStatSetsPerLevel", row),
            ],
            tag,
            &expected,
        );
    }

    reject(
        &[
            (
                "GrantedEffects",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"Unknown6":0,"StatSet":19}}]}"#,
            ),
            (
                "GrantedEffectStatSets",
                r#"{"rows":[{"_row":19,"values":{"Id":"TestSet","ConstantStats":[888],"ConstantStatsValues":[10]}}]}"#,
            ),
        ],
        "const_fk",
        &["row 19", "888"],
    );

    reject(
        &[(
            "GrantedEffects",
            r#"{"rows":[{"_row":23,"values":{"Id":"BrokenSkill","IsSupport":false,"Unknown6":0,"StatSet":777}}]}"#,
        )],
        "statset_fk",
        &["row 23", "777"],
    );
}

#[test]
fn rejects_orphan_flask_properties() {
    reject(
        &[(
            "Flasks",
            r#"{"rows":[{"_row":9,"values":{"BaseItemType":42,"RecoveryTime":30,"LifePerUse":100,"ManaPerUse":0}}]}"#,
        )],
        "flask_fk",
        &["unknown base in Flasks row 9"],
    );
}

#[test]
fn rejects_partial_buff_templates() {
    reject(
        &[
            (
                "BuffDefinitions",
                r#"{"rows":[{"_row":3,"values":{"GrantedStats":[0],"GrantedFlags":[]}}]}"#,
            ),
            (
                "BuffTemplates",
                r#"{"rows":[{"_row":4,"values":{"Id":"ArchonElemental","BuffDefinition":3,"Buff_StatValues":[],"Unknown0":10}}]}"#,
            ),
        ],
        "buff_len",
        &["ArchonElemental", "invalid buff values"],
    );
}

#[test]
fn skill_csd_stays_isolated_from_game_pack_preserves_order_and_units() {
    let constants = game_constants();
    let item_csd = json!({
        "files": {
            "Data/StatDescriptions/stat_descriptions.csd": {
                "records": [{
                    "kind": "description",
                    "ids": ["base_maximum_life"],
                    "groups": [
                        {"declared_language": null, "branches": [{"condition_tokens_raw": ["#"], "template_raw": "{0:+d} to maximum Life", "quantifier_tokens_raw": []}]},
                        {"declared_language": "Simplified Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "最大生命 {0:+d}", "quantifier_tokens_raw": []}]},
                        {"declared_language": "Traditional Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "最大生命 {0:+d}", "quantifier_tokens_raw": []}]}
                    ]
                }]
            }
        }
    });
    let raw = inputs(&[
        ("GameConstants", &constants),
        ("Descriptions", &item_csd.to_string()),
    ]);
    let (pack, mut locales, _) = pobr_pack::compile(&raw).unwrap();
    let baseline_csd = pack.csd.clone();
    let baseline_facts = pack.meta.facts_sha256.clone();

    // Contextual gem file first, general skill file second; non-affine branches are dropped fail-closed.
    let skill_input = serde_json::to_vec(&json!({
        "files": [
            {
                "records": [
                    {
                        "kind": "description",
                        "ids": ["support_damage"],
                        "groups": [
                            {"declared_language": null, "branches": [{"condition_tokens_raw": ["#"], "template_raw": "Supported Skills deal {0}% of Damage", "quantifier_tokens_raw": ["multiplicative_damage_modifier", "1"]}]},
                            {"declared_language": "Simplified Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "被辅助技能造成 {0}% 伤害", "quantifier_tokens_raw": ["multiplicative_damage_modifier", "1"]}]},
                            {"declared_language": "Traditional Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "輔助技能造成 {0}% 傷害", "quantifier_tokens_raw": ["multiplicative_damage_modifier", "1"]}]}
                        ]
                    },
                    {
                        "kind": "description",
                        "ids": ["nonlinear_stat"],
                        "groups": [
                            {"declared_language": null, "branches": [{"condition_tokens_raw": ["1|#"], "template_raw": "Every {0}%", "quantifier_tokens_raw": ["one_hundred_divide_by_value", "1"]}]}
                        ]
                    }
                ]
            },
            {
                "records": [
                    {
                        "kind": "description",
                        "ids": ["support_damage"],
                        "groups": [
                            {"declared_language": null, "branches": [{"condition_tokens_raw": ["#"], "template_raw": "Deals {0}% of Damage", "quantifier_tokens_raw": ["multiplicative_damage_modifier", "1"]}]},
                            {"declared_language": "Simplified Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "造成 {0}% 伤害", "quantifier_tokens_raw": ["multiplicative_damage_modifier", "1"]}]},
                            {"declared_language": "Traditional Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "造成 {0}% 傷害", "quantifier_tokens_raw": ["multiplicative_damage_modifier", "1"]}]}
                        ]
                    },
                    {
                        "kind": "description",
                        "ids": ["cone_distance"],
                        "groups": [
                            {"declared_language": null, "branches": [{"condition_tokens_raw": ["#"], "template_raw": "Cone occurs {0}% farther", "quantifier_tokens_raw": ["multiply_by_four", "1"]}]}
                        ]
                    }
                ]
            }
        ],
        "specific_files": {
            "abyssal_pact": {
                "records": [
                    {
                        "kind": "description",
                        "ids": ["stored_duration"],
                        "groups": [
                            {"declared_language": null, "branches": [{"condition_tokens_raw": ["#"], "template_raw": "Maximum more Duration@{0}%", "quantifier_tokens_raw": ["multiply_by_one_hundred", "1", "canonical_line"]}]},
                            {"declared_language": "Simplified Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "最大额外持续时间@{0}%", "quantifier_tokens_raw": ["multiply_by_one_hundred", "1", "canonical_line"]}]},
                            {"declared_language": "Traditional Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "最大額外持續時間@{0}%", "quantifier_tokens_raw": ["multiply_by_one_hundred", "1", "canonical_line"]}]}
                        ]
                    }
                ]
            },
            "ball_lightning/statset_1": {
                "records": [
                    {
                        "kind": "description",
                        "ids": ["remnant_recover"],
                        "groups": [
                            {"declared_language": null, "branches": [{"condition_tokens_raw": ["#"], "template_raw": "Recover {0}% of maximum Life", "quantifier_tokens_raw": ["divide_by_ten_thousand_1dp", "1"]}]},
                            {"declared_language": "Simplified Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "恢复 {0}% 最大生命", "quantifier_tokens_raw": ["divide_by_ten_thousand_1dp", "1"]}]},
                            {"declared_language": "Traditional Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "恢復 {0}% 最大生命", "quantifier_tokens_raw": ["divide_by_ten_thousand_1dp", "1"]}]}
                        ]
                    },
                    {
                        "kind": "description",
                        "ids": ["raven_interval"],
                        "groups": [
                            {"declared_language": null, "branches": [{"condition_tokens_raw": ["#"], "template_raw": "Raven gain time@{0}s", "quantifier_tokens_raw": ["divide_by_one_thousand", "1"]}]},
                            {"declared_language": "Simplified Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "乌鸦获取间隔@{0}秒", "quantifier_tokens_raw": ["divide_by_one_thousand", "1"]}]},
                            {"declared_language": "Traditional Chinese", "branches": [{"condition_tokens_raw": ["#"], "template_raw": "烏鴉獲取間隔@{0}秒", "quantifier_tokens_raw": ["divide_by_one_thousand", "1"]}]}
                        ]
                    }
                ]
            },
            "blade_vortex/statset_1": {
                "records": [
                    {
                        "kind": "description",
                        "ids": ["blade_orbit_degrees"],
                        "groups": [
                            {"declared_language": null, "branches": [{"condition_tokens_raw": ["#"], "template_raw": "Blade orbit interval@{0}s", "quantifier_tokens_raw": ["degrees_per_second_to_degrees_2dp_if_required", "1"]}]}
                        ]
                    }
                ]
            }
        }
    }))
    .unwrap();

    pobr_pack::compile_skill_csd(&mut locales, &skill_input).unwrap();
    assert_eq!(pack.csd, baseline_csd);
    assert_eq!(pack.meta.facts_sha256, baseline_facts);

    let en = locales.iter().find(|l| l.meta.lang == "en").unwrap();
    assert_eq!(en.csd.len(), 1);
    assert_eq!(en.skill_csd.len(), 3);
    assert_eq!(
        en.skill_csd[0].branches[0].template,
        "Supported Skills deal {0}% of Damage"
    );
    assert_eq!(en.skill_csd[0].branches[0].units, vec![[1.0, -100.0]]);
    assert_eq!(en.skill_csd[1].branches[0].template, "Deals {0}% of Damage");
    assert_eq!(en.skill_csd[2].ids, vec!["cone_distance"]);
    assert_eq!(en.skill_csd[2].branches[0].units, vec![[0.25, 0.0]]);

    assert_eq!(en.specific_skill_csd.len(), 2);
    assert!(!en.specific_skill_csd.contains_key("blade_vortex/statset_1"));
    assert_eq!(
        en.specific_skill_csd["abyssal_pact"][0].branches[0].units,
        vec![[0.01, 0.0]]
    );
    assert_eq!(
        en.specific_skill_csd["ball_lightning/statset_1"][0].branches[0].units,
        vec![[10000.0, 0.0]]
    );
    assert_eq!(
        en.specific_skill_csd["ball_lightning/statset_1"][1].branches[0].units,
        vec![[1000.0, 0.0]]
    );
    for lang in ["zh-CN", "zh-TW"] {
        let loc = locales.iter().find(|l| l.meta.lang == lang).unwrap();
        assert_eq!(loc.specific_skill_csd.len(), 2);
        assert!(loc.specific_skill_csd.contains_key("abyssal_pact"));
        assert!(
            loc.specific_skill_csd
                .contains_key("ball_lightning/statset_1")
        );
    }

    // Round-trip through LocalePack JSON validation with and without skill_csd / specific_skill_csd.
    let parsed =
        pobr_data_model::LocalePack::from_json_slice(&serde_json::to_vec(en).unwrap()).unwrap();
    assert_eq!(parsed.skill_csd, en.skill_csd);
    assert_eq!(parsed.specific_skill_csd, en.specific_skill_csd);
    let mut legacy = en.clone();
    legacy.skill_csd.clear();
    legacy.specific_skill_csd.clear();
    let legacy_json = serde_json::to_string(&legacy).unwrap();
    assert!(!legacy_json.contains("skill_csd"));
    assert!(!legacy_json.contains("specific_skill_csd"));
    let legacy_parsed =
        pobr_data_model::LocalePack::from_json_slice(legacy_json.as_bytes()).unwrap();
    assert!(legacy_parsed.skill_csd.is_empty());
    assert!(legacy_parsed.specific_skill_csd.is_empty());

    // Reject unknown locale codes fail-closed.
    let mut unknown = en.clone();
    unknown.meta.lang = "ja".into();
    let err = pobr_pack::compile_skill_csd(&mut [unknown], &skill_input).unwrap_err();
    assert!(err.contains("unsupported skill_csd locale"), "{err}");
}

#[test]
fn projects_mod_affinity_tags_corrupted_implicits_and_alternate_quality_stats() {
    let constants = game_constants();
    let stats = r#"{"rows":[
        {"_row":0,"values":{"Id":"base_maximum_life","IsLocal":false}},
        {"_row":1,"values":{"Id":"base_cast_speed_+%","IsLocal":false}},
        {"_row":2,"values":{"Id":"active_skill_base_all_damage_%_to_gain_as_fire","IsLocal":false}},
        {"_row":3,"values":{"Id":"base_number_of_projectiles","IsLocal":false}}
    ]}"#;
    let tags = r#"{"rows":[
        {"_row":0,"values":{"Id":"life"}},
        {"_row":1,"values":{"Id":"caster"}}
    ]}"#;
    let affinity_types = r#"{"rows":[
        {"_row":0,"values":{"Tag":0}},
        {"_row":1,"values":{"Tag":1}}
    ]}"#;
    let mods = r#"{"rows":[
        {"_row":0,"values":{"Id":"IncursionArm3","Domain":39,"GenerationType":3,"Level":1,"Stat1":1,"Stat1Min":6,"Stat1Max":10,"ImplicitTags":[1]}},
        {"_row":1,"values":{"Id":"CorruptionIncreasedLife1","Domain":1,"GenerationType":5,"Level":1,"Stat1":0,"Stat1Min":10,"Stat1Max":20,"ImplicitTags":[0]}},
        {"_row":2,"values":{"Id":"UntaggedPrefix1","Domain":1,"GenerationType":1,"Level":1,"Stat1":0,"Stat1Min":5,"Stat1Max":10,"ImplicitTags":[]}}
    ]}"#;
    let bases = r#"{"rows":[
        {"_row":0,"values":{"Id":"Metadata/Items/Incursion/Arm3","Name":"Caster Arm","ItemClass":1,"DropLevel":1,"Implicit_Mods":[0]}}
    ]}"#;
    let effects = r#"{"rows":[
        {"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"Unknown6":0,"StatSet":0,"AdditionalStatSets":[1]}}
    ]}"#;
    let stat_sets = r#"{"rows":[
        {"_row":0,"values":{"Id":"TestSkillPrimary"}},
        {"_row":1,"values":{"Id":"TestSkillExplosion"}}
    ]}"#;
    let quality = r#"{"rows":[
        {"_row":0,"values":{
            "GrantedEffect":0,
            "Stats":[3],
            "StatsValuesPermille":[100],
            "ApplyToStatSets":[0],
            "AlternateStats":[2],
            "AlternateStatsValuesPermille":[1500],
            "AlternateApplyToStatSets":[1]
        }}
    ]}"#;
    let raw = inputs(&[
        ("GameConstants", &constants),
        ("Stats", stats),
        ("Tags", tags),
        ("AffinityTypes", affinity_types),
        ("Mods", mods),
        ("BaseItemTypes", bases),
        ("GrantedEffects", effects),
        ("GrantedEffectStatSets", stat_sets),
        ("GrantedEffectQualityStats", quality),
    ]);
    let (pack, _, _) = pobr_pack::compile(&raw).unwrap();
    assert!(pack.has_mod_affinity_tags());
    assert!(pack.has_alternate_quality_stats());

    // Base implicit, corrupted implicit (domain=1, gen=5), and zero-tag prefix all keep exact affinity_tags.
    assert_eq!(
        pack.native_mod("IncursionArm3").unwrap().affinity_tags,
        Some(2)
    );
    assert_eq!(
        pack.native_mod("CorruptionIncreasedLife1")
            .unwrap()
            .affinity_tags,
        Some(1)
    );
    assert_eq!(
        pack.native_mod("UntaggedPrefix1").unwrap().affinity_tags,
        Some(0)
    );

    // Primary and alternate quality projections honor their own ApplyToStatSets.
    let s0 = pack.skill_set("TestSkill", 0).unwrap();
    let s1 = pack.skill_set("TestSkill", 1).unwrap();
    assert_eq!(
        s0.quality_stats,
        vec![("base_number_of_projectiles".into(), 100)]
    );
    assert!(s0.alternate_quality_stats.is_empty());
    assert!(s1.quality_stats.is_empty());
    assert_eq!(
        s1.alternate_quality_stats,
        vec![(
            "active_skill_base_all_damage_%_to_gain_as_fire".into(),
            1500
        )]
    );
    assert_eq!(s1.quality(20).collect::<Vec<_>>(), vec![]);
    assert_eq!(
        s1.quality_with_alternate(20, true).collect::<Vec<_>>(),
        vec![("active_skill_base_all_damage_%_to_gain_as_fire", 30.0)]
    );
    assert!(!s1.has_quality_stat("active_skill_base_all_damage_%_to_gain_as_fire", false));
    assert!(s1.has_quality_stat("active_skill_base_all_damage_%_to_gain_as_fire", true));

    // Legacy schema-18 JSON without affinity_tags or alternate_quality_stats deserializes fail-closed.
    let mut legacy = serde_json::to_value(&pack).unwrap();
    for m in legacy["mods"].as_array_mut().unwrap() {
        m.as_object_mut().unwrap().remove("affinity_tags");
    }
    for s in legacy["skill_sets"].as_array_mut().unwrap() {
        s.as_object_mut().unwrap().remove("alternate_quality_stats");
    }
    let legacy_pack =
        pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert!(!legacy_pack.has_mod_affinity_tags());
    assert!(!legacy_pack.has_alternate_quality_stats());
    assert_eq!(
        legacy_pack
            .native_mod("IncursionArm3")
            .unwrap()
            .affinity_tags,
        None
    );

    // A reference to a nonexistent stat set must not silently lose a quality effect.
    reject(
        &[
            ("GrantedEffects", effects),
            (
                "GrantedEffectQualityStats",
                r#"{"rows":[{"_row":9,"values":{"GrantedEffect":0,"AlternateStats":[0],"AlternateStatsValuesPermille":[100],"AlternateApplyToStatSets":[2]}}]}"#,
            ),
        ],
        "alt_qual_set",
        &["row 9", "AlternateApplyToStatSets"],
    );

    // Fail-closed validation for malformed alternate quality columns.
    reject(
        &[(
            "GrantedEffectQualityStats",
            r#"{"rows":[{"_row":5,"values":{"GrantedEffect":0,"Stats":[],"StatsValuesPermille":[],"AlternateStats":[0,1],"AlternateStatsValuesPermille":[500]}}]}"#,
        )],
        "alt_qual_len",
        &["row 5", "mismatched", "AlternateStats"],
    );
    reject(
        &[(
            "GrantedEffectQualityStats",
            r#"{"rows":[{"_row":6,"values":{"GrantedEffect":0,"Stats":[],"StatsValuesPermille":[],"AlternateStats":[999],"AlternateStatsValuesPermille":[500]}}]}"#,
        )],
        "alt_qual_fk",
        &["row 6", "AlternateStats", "999"],
    );
    reject(
        &[(
            "GrantedEffectQualityStats",
            r#"{"rows":[{"_row":8,"values":{"GrantedEffect":0,"Stats":[],"StatsValuesPermille":[],"AlternateStats":[],"AlternateStatsValuesPermille":[],"AlternateApplyToStatSets":[0]}}]}"#,
        )],
        "alt_qual_orphan_sets",
        &["row 8", "AlternateApplyToStatSets"],
    );
}

#[test]
fn projects_and_validates_passive_anoint_recipes() {
    let constants = game_constants();
    let bases = r#"{"rows":[
        {"_row":0,"values":{"Id":"Metadata/Items/Currency/DistilledEmotion1","Name":"Diluted Liquid Ire","ItemClass":0,"DropLevel":1}},
        {"_row":1,"values":{"Id":"Metadata/Items/Currency/DistilledEmotion5","Name":"Liquid Envy","ItemClass":0,"DropLevel":1}},
        {"_row":2,"values":{"Id":"Metadata/Items/Currency/EndgameDistilledEmotion3","Name":"Potent Liquid Contempt","ItemClass":0,"DropLevel":1}},
        {"_row":3,"values":{"Id":"Metadata/Items/Amulets/NonCurrency","Name":"Liquid Disgust","ItemClass":0,"DropLevel":1}}
    ]}"#;
    let tree = json!({
        "nodes": {
            "10": {
                "id": "notable_a",
                "name": "Cataclysm",
                "isNotable": true,
                "x": 100,
                "y": 200,
                "recipe": ["LiquidEnvy", "DilutedLiquidIre", "PotentLiquidContempt"]
            },
            "11": {
                "id": "notable_dup",
                "name": "Augmented Flesh",
                "isNotable": true,
                "x": 150,
                "y": 200,
                "recipe": ["PotentLiquidContempt", "LiquidEnvy", "LiquidEnvy"]
            },
            "12": {
                "id": "small_node",
                "name": "Life",
                "x": 200,
                "y": 200
            }
        },
        "skillOverrides": {}
    });
    let (_, _, catalog) = pobr_pack::compile(&inputs(&[
        ("GameConstants", &constants),
        ("BaseItemTypes", bases),
        ("Tree", &tree.to_string()),
    ]))
    .unwrap();
    assert_eq!(
        catalog.passives[0].recipe,
        vec![
            "Liquid Envy",
            "Diluted Liquid Ire",
            "Potent Liquid Contempt"
        ]
    );
    assert_eq!(
        catalog.passives[1].recipe,
        vec!["Potent Liquid Contempt", "Liquid Envy", "Liquid Envy"]
    );
    assert!(catalog.passives[2].recipe.is_empty());
    let serialized = serde_json::to_value(&catalog.passives).unwrap();
    assert_eq!(
        serialized[0]["recipe"],
        json!([
            "Liquid Envy",
            "Diluted Liquid Ire",
            "Potent Liquid Contempt"
        ])
    );
    assert!(serialized[2].get("recipe").is_none());

    // Wrong recipe length fails closed.
    let bad_len = json!({
        "nodes": {"10": {"id": "a", "name": "A", "x": 1, "y": 1, "recipe": ["LiquidEnvy", "DilutedLiquidIre"]}},
        "skillOverrides": {}
    });
    reject(
        &[
            ("GameConstants", &constants),
            ("BaseItemTypes", bases),
            ("Tree", &bad_len.to_string()),
        ],
        "recipe_len",
        &["invalid anoint recipe length 2", "passive 10"],
    );

    // Unknown or non-currency emotion token fails closed.
    let non_currency = json!({
        "nodes": {"10": {"id": "a", "name": "A", "x": 1, "y": 1, "recipe": ["LiquidEnvy", "LiquidDisgust", "LiquidEnvy"]}},
        "skillOverrides": {}
    });
    reject(
        &[
            ("GameConstants", &constants),
            ("BaseItemTypes", bases),
            ("Tree", &non_currency.to_string()),
        ],
        "recipe_non_currency",
        &[
            "unknown anoint recipe emotion",
            "LiquidDisgust",
            "passive 10",
        ],
    );

    // Ambiguous currency token mapping to distinct English names fails closed.
    let ambiguous_bases = r#"{"rows":[
        {"_row":0,"values":{"Id":"Metadata/Items/Currency/EmotionA","Name":"Liquid Envy","ItemClass":0,"DropLevel":1}},
        {"_row":1,"values":{"Id":"Metadata/Items/Currency/EmotionB","Name":"LiquidEnvy","ItemClass":0,"DropLevel":1}}
    ]}"#;
    let ambig_tree = json!({
        "nodes": {"10": {"id": "a", "name": "A", "x": 1, "y": 1, "recipe": ["LiquidEnvy", "LiquidEnvy", "LiquidEnvy"]}},
        "skillOverrides": {}
    });
    reject(
        &[
            ("GameConstants", &constants),
            ("BaseItemTypes", ambiguous_bases),
            ("Tree", &ambig_tree.to_string()),
        ],
        "recipe_ambiguous",
        &[
            "ambiguous anoint recipe emotion",
            "LiquidEnvy",
            "passive 10",
        ],
    );

    // Unexpected recipe on skillOverrides fails closed.
    let override_recipe = json!({
        "nodes": {},
        "skillOverrides": {"2": {"id": "Alt", "name": "Alt", "recipe": ["LiquidEnvy", "LiquidEnvy", "LiquidEnvy"]}}
    });
    reject(
        &[
            ("GameConstants", &constants),
            ("BaseItemTypes", bases),
            ("Tree", &override_recipe.to_string()),
        ],
        "recipe_override",
        &["unexpected anoint recipe on skill override 2"],
    );
}

#[test]
fn projects_support_families_unlock_constraints_base_metadata_item_skills_and_jewel_limits() {
    let constants = game_constants();
    let stats = r#"{"rows":[
        {"_row":0,"values":{"Id":"base_maximum_life","IsLocal":false}},
        {"_row":1,"values":{"Id":"local_is_alternate_tree_jewel","IsLocal":true}},
        {"_row":2,"values":{"Id":"enemy_additional_critical_strike_multiplier_against_self","IsLocal":false}},
        {"_row":3,"values":{"Id":"thunderstorm_wet_debuff_hit_damage_freeze_multiplier_+%_final","IsLocal":false}}
    ]}"#;
    let tags = r#"{"rows":[
        {"_row":0,"values":{"Id":"runeforged"}},
        {"_row":1,"values":{"Id":"not_for_sale"}},
        {"_row":2,"values":{"Id":"jewel"}}
    ]}"#;
    let item_classes = r#"{"rows":[
        {"_row":0,"values":{"Id":"Body Armour","Name":"Body Armours","ItemClassFlags":[5]}},
        {"_row":1,"values":{"Id":"Bow","Name":"Bows","ItemClassFlags":[0]}},
        {"_row":2,"values":{"Id":"Wand","Name":"Wands","ItemClassFlags":[1]}},
        {"_row":3,"values":{"Id":"Ring","Name":"Rings","ItemClassFlags":[]}},
        {"_row":4,"values":{"Id":"Jewel","Name":"Jewels","ItemClassFlags":[]}}
    ]}"#;
    let wieldable = r#"{"rows":[
        {"_row":0,"values":{"ItemClass":1,"TwoWeaponSlots":true}},
        {"_row":1,"values":{"ItemClass":2,"TwoWeaponSlots":false}}
    ]}"#;
    let soul_categories = r#"{"rows":[
        {"_row":0,"values":{"Id":"Armour","TargetItemClasses":[0],"Unknown0":99}},
        {"_row":1,"values":{"Id":"Weapons","TargetItemClasses":[1,2],"Unknown0":99}}
    ]}"#;
    let bases = r#"{"rows":[
        {"_row":0,"values":{"Id":"Metadata/Items/Armours/BodyArmours/FourBody1","Name":"Silk Robe","ItemClass":0,"DropLevel":10,"Tags":[]}},
        {"_row":1,"values":{"Id":"Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1","Name":"Shortbow","ItemClass":1,"DropLevel":1,"Tags":[]}},
        {"_row":2,"values":{"Id":"Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1","Name":"Withered Wand","ItemClass":2,"DropLevel":1,"Tags":[]}},
        {"_row":3,"values":{"Id":"Metadata/Items/Rings/FourRingUnique1","Name":"Hidden Ring","ItemClass":3,"DropLevel":1,"Tags":[]}},
        {"_row":4,"values":{"Id":"Metadata/Items/Armours/BodyArmours/FourBodyVerisium1","Name":"Runemastered Robe","ItemClass":0,"DropLevel":10,"Tags":[0]}},
        {"_row":5,"values":{"Id":"Metadata/Items/Jewels/JewelTimeless","Name":"Timeless Jewel","ItemClass":4,"DropLevel":1,"Tags":[1,2]}},
        {"_row":6,"values":{"Id":"Metadata/Items/Gems/SupportGemFreshClip","Name":"Fresh Clip","ItemClass":3,"DropLevel":1,"Tags":[]}},
        {"_row":7,"values":{"Id":"Metadata/Items/Gems/SupportGemFreshClipTwo","Name":"Rapid Clip","ItemClass":3,"DropLevel":1,"Tags":[]}},
        {"_row":8,"values":{"Id":"Metadata/Items/Gems/SkillGemChaosBolt","Name":"Chaos Bolt","ItemClass":3,"DropLevel":1,"Tags":[]}},
        {"_row":9,"values":{"Id":"Metadata/Items/Gems/SkillGemSnipersMark","Name":"Sniper's Mark","ItemClass":3,"DropLevel":1,"Tags":[]}},
        {"_row":10,"values":{"Id":"Metadata/Items/Gems/SkillGemThunderstorm","Name":"Thunderstorm","ItemClass":3,"DropLevel":1,"Tags":[]}}
    ]}"#;
    let active_skill_types = r#"{"rows":[
        {"_row":0,"values":{"Id":"Mark"}},
        {"_row":1,"values":{"Id":"Spell"}}
    ]}"#;
    let active_skills = r#"{"rows":[
        {"_row":0,"values":{"Id":"chaos_bolt","DisplayedName":"Chaos Bolt","ActiveSkillTypes":[1]}},
        {"_row":1,"values":{"Id":"snipers_mark","DisplayedName":"Sniper's Mark","ActiveSkillTypes":[0]}},
        {"_row":2,"values":{"Id":"thunderstorm","DisplayedName":"Thunderstorm","ActiveSkillTypes":[1]}}
    ]}"#;
    let effects = r#"{"rows":[
        {"_row":0,"values":{"Id":"SupportFreshClipPlayer","IsSupport":true,"Unknown6":0,"StatSet":0}},
        {"_row":1,"values":{"Id":"SupportFreshClipPlayerTwo","IsSupport":true,"Unknown6":0,"StatSet":1}},
        {"_row":2,"values":{"Id":"WeaponGrantedChaosboltPlayer","IsSupport":false,"ActiveSkill":0,"Unknown6":0,"StatSet":2}},
        {"_row":3,"values":{"Id":"SnipersMarkPlayer","IsSupport":false,"ActiveSkill":1,"Unknown6":0,"StatSet":3}},
        {"_row":4,"values":{"Id":"ThunderstormPlayer","IsSupport":false,"ActiveSkill":2,"Unknown6":0,"StatSet":4}}
    ]}"#;
    let stat_sets = r#"{"rows":[
        {"_row":0,"values":{"Id":"FreshClipSet"}},
        {"_row":1,"values":{"Id":"FreshClipTwoSet"}},
        {"_row":2,"values":{"Id":"ChaosBoltSet"}},
        {"_row":3,"values":{"Id":"SnipersMarkSet"}},
        {"_row":4,"values":{"Id":"ThunderstormSet","ConstantStats":[3],"ConstantStatsValues":[25]}}
    ]}"#;
    let quality = r#"{"rows":[
        {"_row":0,"values":{"GrantedEffect":3,"Stats":[2],"StatsValuesPermille":[500],"ApplyToStatSets":[]}}
    ]}"#;
    let gem_effects = r#"{"rows":[
        {"_row":0,"values":{"Id":"ge0","Name":"Fresh Clip","GrantedEffect":0}},
        {"_row":1,"values":{"Id":"ge1","Name":"Rapid Clip","GrantedEffect":1}},
        {"_row":2,"values":{"Id":"ge2","Name":"Chaos Bolt","GrantedEffect":2}},
        {"_row":3,"values":{"Id":"ge3","Name":"Sniper's Mark","GrantedEffect":3}},
        {"_row":4,"values":{"Id":"ge4","Name":"Thunderstorm","GrantedEffect":4}}
    ]}"#;
    let skill_gems = r#"{"rows":[
        {"_row":0,"values":{"BaseItemType":6,"GemColour":2,"CraftingTypes":[1],"GemEffects":[0]}},
        {"_row":1,"values":{"BaseItemType":7,"GemColour":2,"CraftingTypes":[1],"GemEffects":[1]}},
        {"_row":2,"values":{"BaseItemType":8,"GemColour":3,"CraftingTypes":[],"GemEffects":[2]}},
        {"_row":3,"values":{"BaseItemType":9,"GemColour":2,"CraftingTypes":[1],"GemEffects":[3]}},
        {"_row":4,"values":{"BaseItemType":10,"GemColour":3,"CraftingTypes":[1],"GemEffects":[4]}}
    ]}"#;
    let support_families = r#"{"rows":[
        {"_row":0,"values":{"Id":"FreshClip"}},
        {"_row":1,"values":{"Id":"AmmoSpeed"}}
    ]}"#;
    let support_gems = r#"{"rows":[
        {"_row":0,"values":{"SkillGem":0,"Family":[0],"IsLineage":false}},
        {"_row":1,"values":{"SkillGem":1,"Family":[1,0],"IsLineage":true}}
    ]}"#;
    let attr_reqs = r#"{"rows":[
        {"_row":0,"values":{"BaseItemType":0,"ReqStr":0,"ReqDex":0,"ReqInt":45}},
        {"_row":1,"values":{"BaseItemType":1,"ReqStr":10,"ReqDex":30,"ReqInt":0}}
    ]}"#;
    let inherent = r#"{"rows":[
        {"_row":0,"values":{"BaseItemType":2,"SkillsGranted":[2],"NoReservation":false}}
    ]}"#;
    let words = r#"{"rows":[
        {"_row":10,"values":{"Text":"Grand Spectrum","HASH32":1,"Text2":"Grand Spectrum"}},
        {"_row":11,"values":{"Text":"Prism of Belief","HASH32":2,"Text2":"Prism of Belief"}}
    ]}"#;
    let jewel_limits = r#"{"rows":[
        {"_row":0,"values":{"JewelName":10,"Limit":3}},
        {"_row":1,"values":{"JewelName":11,"Limit":1}}
    ]}"#;
    let ascendancy = r#"{"rows":[{"_row":0,"values":{"Id":"Druid1","Name":"Oracle"}}]}"#;
    let passive_skills = r#"{"rows":[
        {"_row":0,"values":{"Id":"oracle_unlock","Name":"The Unseen Path","Ascendancy":0,"QuestFlag":7}},
        {"_row":1,"values":{"Id":"oracle_hidden","Name":"Hidden Forms","IsNotable":true,"IsAttribute":true}}
    ]}"#;
    let mods = r#"{"rows":[
        {"_row":0,"values":{"Id":"IncreasedLife1","Domain":1,"GenerationType":1,"Level":1,"Families":[42,12,42],"Stat1":0,"Stat1Min":10,"Stat1Max":20,"ImplicitTags":[]}}
    ]}"#;
    let graph = r#"{"class_overrides":[],"definitions":[],"default_graph_instances":[
        {"graph_id":5571,"definition":{"row":0}},
        {"graph_id":479,"definition":{"row":1}}
    ]}"#;
    let tree = json!({
        "classes": [{"name": "Druid", "base_str": 11, "base_dex": 7, "base_int": 11, "ascendancies": [{"id": "Druid1", "name": "Oracle"}]}],
        "nodes": {
            "5571": {"id": "oracle_unlock", "name": "The Unseen Path", "ascendancyId": "Druid1", "classStartIndex": [0], "x": 10, "y": 10, "isFree": true, "grantedPassivePoints": 1},
            "479": {"id": "oracle_hidden", "name": "Hidden Forms", "isNotable": true, "isBlighted": true, "multipleChoiceParent": 5571, "weaponPassivePointsGranted": 6, "x": 20, "y": 20, "unlockConstraint": {"ascendancy": "Druid1", "nodes": [5571, 5571]}}
        },
        "skillOverrides": {}
    });

    let raw = inputs(&[
        ("GameConstants", &constants),
        ("Stats", stats),
        ("Tags", tags),
        ("Mods", mods),
        ("ItemClasses", item_classes),
        ("WieldableClasses", wieldable),
        ("SoulCoreStatCategories", soul_categories),
        ("AttributeRequirements", attr_reqs),
        ("BaseItemTypes", bases),
        ("ActiveSkillType", active_skill_types),
        ("ActiveSkills", active_skills),
        ("GrantedEffects", effects),
        ("GrantedEffectStatSets", stat_sets),
        ("GrantedEffectQualityStats", quality),
        ("GemEffects", gem_effects),
        ("SkillGems", skill_gems),
        ("SupportGemFamily", support_families),
        ("SupportGems", support_gems),
        ("ItemInherentSkills", inherent),
        ("Words", words),
        ("UniqueJewelLimits", jewel_limits),
        ("Ascendancy", ascendancy),
        ("PassiveSkills", passive_skills),
        ("Graph", graph),
        ("Tree", &tree.to_string()),
    ]);
    let (pack, _, catalog) = pobr_pack::compile(&raw).unwrap();

    // Round-trip through GamePack::from_json_slice validator.
    let reparsed =
        pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&pack).unwrap()).unwrap();
    assert_eq!(reparsed, pack);

    // Issue #8: Support gem families (sorted & deduped, mirrored onto UiSkillEntry).
    assert_eq!(
        pack.primary_skill_set("SupportFreshClipPlayer")
            .unwrap()
            .gem_families,
        vec!["FreshClip"]
    );
    assert_eq!(
        pack.primary_skill_set("SupportFreshClipPlayerTwo")
            .unwrap()
            .gem_families,
        vec!["AmmoSpeed", "FreshClip"]
    );
    assert_eq!(
        catalog
            .skills
            .iter()
            .find(|s| s.id == "SupportFreshClipPlayerTwo")
            .unwrap()
            .gem_families,
        vec!["AmmoSpeed", "FreshClip"]
    );

    assert!(
        !pack
            .primary_skill_set("SupportFreshClipPlayer")
            .unwrap()
            .is_lineage
    );
    assert!(
        pack.primary_skill_set("SupportFreshClipPlayerTwo")
            .unwrap()
            .is_lineage
    );
    assert!(
        catalog
            .skills
            .iter()
            .find(|s| s.id == "SupportFreshClipPlayerTwo")
            .unwrap()
            .is_lineage
    );

    // Issue #9: Unlock constraints and adjacent tree metadata on both PassiveNodeRecord and UiPassiveNode.
    let expected_uc = pobr_data_model::UnlockConstraint {
        ascendancy: Some("Druid1".into()),
        nodes: vec![5571],
    };
    let p479 = pack.passive(479).unwrap();
    assert_eq!(p479.unlock_constraint.as_ref(), Some(&expected_uc));
    assert!(p479.is_blighted && !p479.is_free && p479.is_attribute && !p479.is_quest_reward);
    assert_eq!(p479.multiple_choice_parent, Some(5571));
    assert_eq!(p479.weapon_passive_points, 6);
    let p5571 = pack.passive(5571).unwrap();
    assert!(p5571.unlock_constraint.is_none() && p5571.is_free && p5571.is_quest_reward);
    assert_eq!(p5571.granted_passive_points, 1);
    assert_eq!(pack.classes["Druid"].base_str, 11);
    assert_eq!(pack.classes["Druid"].start_node, Some(5571));
    assert_eq!(pack.classes["Druid"].ascendancies, vec!["Druid1"]);
    assert_eq!(
        pack.native_mod("IncreasedLife1").unwrap().families,
        vec![12, 42]
    );
    assert!(!pack.extra_constants.is_empty());
    assert_eq!(
        pack.primary_skill_set("SnipersMarkPlayer")
            .unwrap()
            .crafting_types,
        vec![1]
    );
    let ui_p479 = catalog.passives.iter().find(|p| p.id == 479).unwrap();
    assert_eq!(ui_p479.unlock_constraint.as_ref(), Some(&expected_uc));
    assert!(ui_p479.is_blighted && ui_p479.multiple_choice_parent == Some(5571));
    assert_eq!(ui_p479.weapon_passive_points, 6);

    // Issue #10: Base-item hidden flag, req_str/dex/int, tags, item_classes & uncorrupted max_sockets cap.
    assert_eq!(pack.item_classes[&0].id, "Body Armour");
    assert_eq!(pack.item_classes[&0].max_sockets, 2);
    assert!(pack.item_classes[&1].two_handed && pack.item_classes[&1].max_sockets == 2);
    assert!(!pack.item_classes[&2].two_handed && pack.item_classes[&2].max_sockets == 1);
    let body = pack
        .base_item("Metadata/Items/Armours/BodyArmours/FourBody1")
        .unwrap();
    assert!(!body.hidden && body.max_sockets == 2 && body.req_int == 45);
    let bow = pack
        .base_item("Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1")
        .unwrap();
    assert!(!bow.hidden && bow.max_sockets == 2 && bow.req_str == 10 && bow.req_dex == 30);
    let wand = pack
        .base_item("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1")
        .unwrap();
    assert!(!wand.hidden && wand.max_sockets == 1 && !wand.no_reservation_grants);
    assert_eq!(wand.granted_skills, vec!["WeaponGrantedChaosboltPlayer"]);
    let ring_unique = pack
        .base_item("Metadata/Items/Rings/FourRingUnique1")
        .unwrap();
    assert!(ring_unique.hidden && ring_unique.max_sockets == 0);
    let runemastered = pack
        .base_item("Metadata/Items/Armours/BodyArmours/FourBodyVerisium1")
        .unwrap();
    assert!(
        runemastered.hidden
            && runemastered.max_sockets == 2
            && runemastered.tags == vec!["runeforged"]
    );
    let timeless = pack
        .base_item("Metadata/Items/Jewels/JewelTimeless")
        .unwrap();
    assert!(!timeless.hidden && timeless.max_sockets == 0);
    let ui_wand = catalog
        .bases
        .iter()
        .find(|b| b.id == "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1")
        .unwrap();
    assert!(!ui_wand.hidden && ui_wand.max_sockets == 1);
    assert_eq!(ui_wand.granted_skills, vec!["WeaponGrantedChaosboltPlayer"]);

    // Issue #11: Sniper's Mark & Thunderstorm model recognition.
    let snipers = pack.primary_skill_set("SnipersMarkPlayer").unwrap();
    assert!(snipers.supported_mark());
    assert!(snipers.projects_buff());
    assert!(snipers.is_buff(None, false));
    assert!(!snipers.uncraftable_gem);
    let storm = pack.primary_skill_set("ThunderstormPlayer").unwrap();
    assert_eq!(
        storm.target_effect(),
        Some(pobr_data_model::skills::DRENCHED)
    );
    assert_eq!(
        catalog
            .skills
            .iter()
            .find(|s| s.id == "ThunderstormPlayer")
            .unwrap()
            .secondary_effect
            .as_deref(),
        Some("ThunderstormPlayer")
    );

    // Issue #12: Item-granted skills, uncraftable gem flag, and unique jewel limits + Historic.
    let chaos = pack
        .primary_skill_set("WeaponGrantedChaosboltPlayer")
        .unwrap();
    assert!(chaos.uncraftable_gem);
    assert_eq!(
        pack.item_granted_skills["WeaponGrantedChaosboltPlayer"],
        pobr_data_model::ItemGrantedSkill {
            base_items: vec!["Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1".into()],
            no_reservation: false,
        }
    );
    assert_eq!(
        pack.jewel_limits["Grand Spectrum"],
        pobr_data_model::JewelLimit {
            limit: 3,
            group: None,
        }
    );
    assert_eq!(
        pack.jewel_limits["Prism of Belief"],
        pobr_data_model::JewelLimit {
            limit: 1,
            group: None,
        }
    );
    let historic = pobr_data_model::JewelLimit {
        limit: 1,
        group: Some("Historic".into()),
    };
    assert_eq!(pack.jewel_limits["local_is_alternate_tree_jewel"], historic);
    assert_eq!(
        pack.jewel_limits["Metadata/Items/Jewels/JewelTimeless"],
        historic
    );

    // Fail-closed checks for all new projections.
    reject(
        &[
            ("GameConstants", &constants),
            (
                "SupportGems",
                r#"{"rows":[{"_row":3,"values":{"SkillGem":999,"Family":[0]}}]}"#,
            ),
            ("SupportGemFamily", support_families),
        ],
        "support_gem_fk",
        &["SupportGems row 3", "999"],
    );
    reject(
        &[
            ("GameConstants", &constants),
            (
                "GrantedEffects",
                r#"{"rows":[{"_row":0,"values":{"Id":"SupportFreshClipPlayer","IsSupport":true,"Unknown6":0,"StatSet":0}}]}"#,
            ),
            (
                "GrantedEffectStatSets",
                r#"{"rows":[{"_row":0,"values":{"Id":"FreshClipSet"}}]}"#,
            ),
            (
                "GemEffects",
                r#"{"rows":[{"_row":0,"values":{"Id":"ge0","Name":"Fresh Clip","GrantedEffect":0}}]}"#,
            ),
            (
                "SkillGems",
                r#"{"rows":[{"_row":0,"values":{"GemColour":2,"GemEffects":[0]}}]}"#,
            ),
            (
                "SupportGems",
                r#"{"rows":[{"_row":4,"values":{"SkillGem":0,"Family":[99]}}]}"#,
            ),
        ],
        "support_family_fk",
        &["SupportGems row 4", "99"],
    );
    reject(
        &[
            ("GameConstants", &constants),
            ("Ascendancy", ascendancy),
            ("PassiveSkills", passive_skills),
            ("Graph", graph),
            (
                "Tree",
                r#"{"nodes":{"479":{"x":1,"y":1,"unlockConstraint":{"ascendancy":"UnknownAsc","nodes":[5571]}}},"skillOverrides":{}}"#,
            ),
        ],
        "unlock_unknown_asc",
        &["unknown unlockConstraint ascendancy", "UnknownAsc", "479"],
    );
    reject(
        &[
            ("GameConstants", &constants),
            ("Ascendancy", ascendancy),
            ("PassiveSkills", passive_skills),
            ("Graph", graph),
            (
                "Tree",
                r#"{"nodes":{"479":{"x":1,"y":1,"unlockConstraint":{"nodes":[99999]}}},"skillOverrides":{}}"#,
            ),
        ],
        "unlock_unknown_node",
        &["unlockConstraint on passive 479", "99999"],
    );
    reject(
        &[
            ("GameConstants", &constants),
            (
                "ItemInherentSkills",
                r#"{"rows":[{"_row":5,"values":{"BaseItemType":999,"SkillsGranted":[0],"NoReservation":false}}]}"#,
            ),
        ],
        "inherent_bad_base",
        &["ItemInherentSkills row 5", "999"],
    );
    reject(
        &[
            ("GameConstants", &constants),
            ("Words", words),
            (
                "UniqueJewelLimits",
                r#"{"rows":[{"_row":2,"values":{"JewelName":10,"Limit":0}}]}"#,
            ),
        ],
        "jewel_limit_zero",
        &["invalid jewel limit 0", "Grand Spectrum"],
    );
}

#[test]
fn projects_and_validates_unique_mod_affinities_and_locale_unique_jewel_names() {
    let constants = game_constants();
    let stats = r#"{"rows":[
        {"_row":0,"values":{"Id":"base_cold_damage_resistance_%","IsLocal":false}},
        {"_row":1,"values":{"Id":"base_cannot_be_chilled","IsLocal":false}},
        {"_row":2,"values":{"Id":"base_maximum_life","IsLocal":false}},
        {"_row":3,"values":{"Id":"mark_effect_+%","IsLocal":false}}
    ]}"#;
    let tags = r#"{"rows":[
        {"_row":0,"values":{"Id":"cold"}},
        {"_row":1,"values":{"Id":"resistance"}},
        {"_row":2,"values":{"Id":"life"}}
    ]}"#;
    let affinity_types = r#"{"rows":[
        {"_row":0,"values":{"Tag":0}},
        {"_row":1,"values":{"Tag":1}},
        {"_row":2,"values":{"Tag":2}}
    ]}"#;
    let mods = r#"{"rows":[
        {"_row":0,"values":{"Id":"UniqueColdRes1","Domain":1,"GenerationType":3,"Level":1,"Stat1":0,"Stat1Min":20,"Stat1Max":30,"ImplicitTags":[0,1]}},
        {"_row":1,"values":{"Id":"UniqueColdResDup","Domain":1,"GenerationType":3,"Level":1,"Stat1":0,"Stat1Min":20,"Stat1Max":30,"ImplicitTags":[0,1]}},
        {"_row":2,"values":{"Id":"UniqueByrnabasCold","Domain":1,"GenerationType":3,"Level":1,"Stat1":0,"Stat1Min":30,"Stat1Max":40,"Stat2":1,"Stat2Min":1,"Stat2Max":1,"ImplicitTags":[]}},
        {"_row":3,"values":{"Id":"UniqueLifeUnambiguous","Domain":1,"GenerationType":3,"Level":1,"Stat1":2,"Stat1Min":50,"Stat1Max":80,"ImplicitTags":[2]}},
        {"_row":4,"values":{"Id":"RingImplicitColdRes","Domain":1,"GenerationType":3,"Level":1,"Stat1":0,"Stat1Min":20,"Stat1Max":30,"ImplicitTags":[0,1]}},
        {"_row":5,"values":{"Id":"BodyImplicitMark","Domain":1,"GenerationType":3,"Level":1,"Stat1":3,"Stat1Min":15,"Stat1Max":20,"ImplicitTags":[]}},
        {"_row":6,"values":{"Id":"TalismanImplicitMark","Domain":1,"GenerationType":3,"Level":1,"Stat1":3,"Stat1Min":10,"Stat1Max":20,"ImplicitTags":[2]}}
    ]}"#;
    let bases = r#"{"rows":[
        {"_row":0,"values":{"Id":"Metadata/Items/Rings/Ring1","Name":"Ring","ItemClass":0,"DropLevel":1,"Implicit_Mods":[4]}},
        {"_row":1,"values":{"Id":"Metadata/Items/Armours/Body1","Name":"Body","ItemClass":0,"DropLevel":1,"Implicit_Mods":[5,6]}}
    ]}"#;
    let raw = inputs(&[
        ("GameConstants", &constants),
        ("Stats", stats),
        ("Tags", tags),
        ("AffinityTypes", affinity_types),
        ("Mods", mods),
        ("BaseItemTypes", bases),
    ]);
    let (pack, locales, _) = pobr_pack::compile(&raw).unwrap();

    // Base implicits stay in pack.mods; unique explicit rows do not bloat pack.mods.
    assert!(pack.native_mod("RingImplicitColdRes").is_some());
    assert!(pack.native_mod("UniqueColdRes1").is_none());
    assert!(pack.native_mod("UniqueByrnabasCold").is_none());

    // Only deduplicated unique explicit rows touching ambiguous unique stats appear in unique_mods.
    assert_eq!(
        pack.affinities.unique_mods,
        vec![
            pobr_data_model::pack::UniqueModAffinity {
                stats: vec![("base_cold_damage_resistance_%".into(), 20, 30)],
                tags: 3,
            },
            pobr_data_model::pack::UniqueModAffinity {
                stats: vec![
                    ("base_cold_damage_resistance_%".into(), 30, 40),
                    ("base_cannot_be_chilled".into(), 1, 1),
                ],
                tags: 0,
            },
        ]
    );

    // Round-trip through GamePack::from_json_slice and legacy schema-18 compatibility.
    let parsed =
        pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&pack).unwrap()).unwrap();
    assert_eq!(parsed.affinities.unique_mods, pack.affinities.unique_mods);

    let mut legacy = serde_json::to_value(&pack).unwrap();
    legacy["affinities"]
        .as_object_mut()
        .unwrap()
        .remove("unique_mods");
    let legacy_pack =
        pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert!(legacy_pack.affinities.unique_mods.is_empty());

    // Fail-closed validation for invalid unique_mods entries.
    for bad in [
        json!([{"stats": [], "tags": 0}]),
        json!([{"stats": [["", 1, 2]], "tags": 0}]),
        json!([{"stats": [["   ", 1, 2]], "tags": 0}]),
        json!([{"stats": [[" base_cold_damage_resistance_%", 1, 2]], "tags": 0}]),
        json!([{"stats": [["not-a-stat", 1, 2]], "tags": 0}]),
        json!([{"stats": [["base_cold_damage_resistance_%", 40, 30]], "tags": 0}]),
        json!([{"stats": [["base_cold_damage_resistance_%", 10, 20]], "tags": 16}]),
    ] {
        let mut mutated = serde_json::to_value(&pack).unwrap();
        mutated["affinities"]["unique_mods"] = bad;
        let err =
            pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&mutated).unwrap())
                .unwrap_err();
        assert!(err.contains("affinities.unique_mods"), "{err}");
    }

    // LocalePack unique_jewel_names round-trip, legacy omission, and fail-closed rejection.
    let mut loc = locales
        .into_iter()
        .find(|l| l.meta.lang == "zh-CN")
        .unwrap();
    let legacy_loc_json = serde_json::to_string(&loc).unwrap();
    assert!(!legacy_loc_json.contains("unique_jewel_names"));
    assert!(
        pobr_data_model::LocalePack::from_json_slice(legacy_loc_json.as_bytes())
            .unwrap()
            .unique_jewel_names
            .is_empty()
    );
    loc.unique_jewel_names
        .insert("Grand Spectrum".into(), "聚光之石".into());
    let parsed_loc =
        pobr_data_model::LocalePack::from_json_slice(&serde_json::to_vec(&loc).unwrap()).unwrap();
    assert_eq!(parsed_loc.unique_jewel_names["Grand Spectrum"], "聚光之石");

    for (k, v) in [("", "聚光之石"), ("Grand Spectrum", "   ")] {
        let mut bad_loc = loc.clone();
        bad_loc.unique_jewel_names.insert(k.into(), v.into());
        let err =
            pobr_data_model::LocalePack::from_json_slice(&serde_json::to_vec(&bad_loc).unwrap())
                .unwrap_err();
        assert!(err.contains("unique_jewel_names"), "{err}");
    }
}

#[test]
fn charm_utility_buffs_tactician_auras_and_player_buff_templates_compile_and_fail_closed() {
    let constants = game_constants();
    let stats = r#"{"rows":[
        {"_row":0,"values":{"Id":"base_chaos_damage_resistance_%","IsLocal":false}},
        {"_row":1,"values":{"Id":"base_immune_to_freeze","IsLocal":false}},
        {"_row":2,"values":{"Id":"skill_speed_+%","IsLocal":false}},
        {"_row":3,"values":{"Id":"fire_damage_with_spell_skills_+%_final_from_archon_buff","IsLocal":false}},
        {"_row":4,"values":{"Id":"have_archon_fire","IsLocal":false}},
        {"_row":5,"values":{"Id":"base_movement_velocity_+%","IsLocal":false}},
        {"_row":6,"values":{"Id":"buff_impl_stat","IsLocal":false}}
    ]}"#;
    let base_items = r#"{"rows":[
        {"_row":0,"values":{"Id":"Metadata/Items/Flasks/FourCharm1","Name":"Thawing Charm","ItemClass":0,"DropLevel":1}},
        {"_row":1,"values":{"Id":"Metadata/Items/Flasks/FourCharm11","Name":"Amethyst Charm","ItemClass":0,"DropLevel":1}},
        {"_row":2,"values":{"Id":"Metadata/Items/Flasks/FourFlaskLife1","Name":"Lesser Life Flask","ItemClass":0,"DropLevel":1}}
    ]}"#;
    let charges = r#"{"rows":[
        {"_row":0,"values":{"BaseItemTypesKey":"Metadata/Items/Flasks/FourCharm1","MaxCharges":80,"PerCharge":80}},
        {"_row":1,"values":{"BaseItemTypesKey":"Metadata/Items/Flasks/FourCharm11","MaxCharges":80,"PerCharge":80}},
        {"_row":2,"values":{"BaseItemTypesKey":"Metadata/Items/Flasks/FourFlaskLife1","MaxCharges":70,"PerCharge":10}}
    ]}"#;
    let buff_defs = r#"{"rows":[
        {"_row":0,"values":{"GrantedStats":[],"GrantedFlags":[1]}},
        {"_row":1,"values":{"GrantedStats":[0],"GrantedFlags":[]}},
        {"_row":2,"values":{"GrantedStats":[2],"GrantedFlags":[]}},
        {"_row":3,"values":{"GrantedStats":[3],"GrantedFlags":[4]}},
        {"_row":4,"values":{"GrantedStats":[5],"GrantedFlags":[]}},
        {"_row":5,"values":{"GrantedStats":[6],"GrantedFlags":[]}}
    ]}"#;
    let utility_buffs = r#"{"rows":[
        {"_row":0,"values":{"BuffDefinition":0,"StatValues":[]}},
        {"_row":1,"values":{"BuffDefinition":1,"StatValues":[18]}}
    ]}"#;
    let flasks = r#"{"rows":[
        {"_row":0,"values":{"BaseItemType":0,"RecoveryTime":30,"LifePerUse":0,"ManaPerUse":0,"UtilityBuff":[0]}},
        {"_row":1,"values":{"BaseItemType":1,"RecoveryTime":40,"LifePerUse":0,"ManaPerUse":0,"UtilityBuff":[1]}},
        {"_row":2,"values":{"BaseItemType":2,"RecoveryTime":30,"LifePerUse":50,"ManaPerUse":0,"UtilityBuff":[]}}
    ]}"#;
    let active_skills = r#"{"rows":[
        {"_row":7,"values":{"Id":"artillery_ballista","DisplayedName":"Artillery Ballista"}}
    ]}"#;
    let buff_templates = r#"{"rows":[
        {"_row":10,"values":{"Id":"PlayerTacticianRipwireAura","BuffDefinition":2,"Buff_StatValues":[20],"Unknown0":0}},
        {"_row":11,"values":{"Id":"ArchonFire","BuffDefinition":3,"Buff_StatValues":[25],"Unknown0":10}},
        {"_row":12,"values":{"Id":"DeadeyeTailwind","BuffDefinition":4,"Buff_StatValues":[1],"Unknown0":0}},
        {"_row":13,"values":{"Id":"UnrelatedPoE1Buff","BuffDefinition":4,"Buff_StatValues":[99],"Unknown0":0}}
    ]}"#;
    let tactician = r#"{"rows":[
        {"_row":0,"values":{"ActiveSkill":7,"BuffTemplate":10}}
    ]}"#;
    let stat_sets = r#"{"rows":[
        {"_row":0,"values":{"Id":"ArtilleryPrimary"}},
        {"_row":1,"values":{"Id":"ArtillerySecondary"}}
    ]}"#;
    let effects = r#"{"rows":[
        {"_row":0,"values":{"Id":"ArtilleryBallistaPlayer","ActiveSkill":7,"Unknown6":0,"StatSet":0,"AdditionalStatSets":[1]}}
    ]}"#;

    let raw = inputs(&[
        ("GameConstants", &constants),
        ("Stats", stats),
        ("BaseItemTypes", base_items),
        ("ComponentCharges", charges),
        ("BuffDefinitions", buff_defs),
        ("UtilityFlaskBuffs", utility_buffs),
        ("Flasks", flasks),
        ("ActiveSkills", active_skills),
        ("BuffTemplates", buff_templates),
        ("TacticianTotemBuffs", tactician),
        ("GrantedEffectStatSets", stat_sets),
        ("GrantedEffects", effects),
    ]);
    let (pack, _, _) = pobr_pack::compile(&raw).unwrap();

    // Base charm buffs compiled cleanly onto BaseItemRecord; life flask stays empty.
    assert_eq!(
        pack.base_item("Metadata/Items/Flasks/FourCharm1")
            .unwrap()
            .flask_buff_stats,
        vec![("base_immune_to_freeze".into(), 1)]
    );
    assert_eq!(
        pack.base_item("Metadata/Items/Flasks/FourCharm11")
            .unwrap()
            .flask_buff_stats,
        vec![("base_chaos_damage_resistance_%".into(), 18)]
    );
    assert!(
        pack.base_item("Metadata/Items/Flasks/FourFlaskLife1")
            .unwrap()
            .flask_buff_stats
            .is_empty()
    );

    // Player buff templates include Tactician, ArchonFire, DeadeyeTailwind and exclude unrelated PoE1 rows.
    assert_eq!(pack.buff_templates.len(), 3);
    assert_eq!(
        pack.buff_templates["ArchonFire"]
            .stats
            .get("fire_damage_with_spell_skills_+%_final_from_archon_buff"),
        Some(&25)
    );
    assert_eq!(
        pack.buff_templates["ArchonFire"]
            .stats
            .get("have_archon_fire"),
        Some(&1)
    );
    assert_eq!(
        pack.buff_templates["DeadeyeTailwind"]
            .stats
            .get("base_movement_velocity_+%"),
        Some(&1)
    );
    assert!(!pack.buff_templates.contains_key("UnrelatedPoE1Buff"));

    // Tactician buff attaches only to primary stat set, never secondary sets.
    let primary = pack.primary_skill_set("ArtilleryBallistaPlayer").unwrap();
    assert_eq!(
        primary.tactician_buff.as_deref(),
        Some("PlayerTacticianRipwireAura")
    );
    let secondary = pack
        .skill_sets
        .iter()
        .find(|s| s.effect_id == "ArtilleryBallistaPlayer" && !s.is_primary)
        .unwrap();
    assert!(secondary.tactician_buff.is_none());

    // Round-trip + legacy schema-18 compatibility (omitted optional fields).
    let parsed =
        pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&pack).unwrap()).unwrap();
    assert_eq!(
        parsed
            .base_item("Metadata/Items/Flasks/FourCharm11")
            .unwrap()
            .flask_buff_stats,
        vec![("base_chaos_damage_resistance_%".into(), 18)]
    );
    let mut legacy = serde_json::to_value(&pack).unwrap();
    for b in legacy["base_items"].as_array_mut().unwrap() {
        b.as_object_mut().unwrap().remove("flask_buff_stats");
    }
    for s in legacy["skill_sets"].as_array_mut().unwrap() {
        s.as_object_mut().unwrap().remove("tactician_buff");
    }
    let legacy_pack =
        pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert!(
        legacy_pack
            .base_item("Metadata/Items/Flasks/FourCharm11")
            .unwrap()
            .flask_buff_stats
            .is_empty()
    );
    assert!(
        legacy_pack
            .primary_skill_set("ArtilleryBallistaPlayer")
            .unwrap()
            .tactician_buff
            .is_none()
    );

    // Fail-closed compile checks.
    reject(
        &[
            ("Stats", stats),
            ("BaseItemTypes", base_items),
            ("ComponentCharges", charges),
            ("BuffDefinitions", buff_defs),
            ("UtilityFlaskBuffs", utility_buffs),
            (
                "Flasks",
                r#"{"rows":[{"_row":0,"values":{"BaseItemType":0,"RecoveryTime":30,"LifePerUse":0,"ManaPerUse":0,"UtilityBuff":[]}}]}"#,
            ),
        ],
        "empty_charm_buff",
        &["missing charm utility buff"],
    );
    reject(
        &[
            ("Stats", stats),
            ("BaseItemTypes", base_items),
            ("ComponentCharges", charges),
            ("BuffDefinitions", buff_defs),
            ("UtilityFlaskBuffs", utility_buffs),
            (
                "Flasks",
                r#"{"rows":[{"_row":0,"values":{"BaseItemType":0,"RecoveryTime":30,"LifePerUse":0,"ManaPerUse":0,"UtilityBuff":[99]}}]}"#,
            ),
        ],
        "missing_utility_buff_fk",
        &["unknown UtilityFlaskBuffs row 99"],
    );
    reject(
        &[
            ("Stats", stats),
            ("ActiveSkills", active_skills),
            ("BuffDefinitions", buff_defs),
            ("BuffTemplates", buff_templates),
            (
                "TacticianTotemBuffs",
                r#"{"rows":[{"_row":0,"values":{"ActiveSkill":999,"BuffTemplate":10}}]}"#,
            ),
        ],
        "tactician_unknown_skill",
        &["unknown ActiveSkill 999"],
    );
    reject(
        &[
            ("Stats", stats),
            ("ActiveSkills", active_skills),
            ("BuffDefinitions", buff_defs),
            ("BuffTemplates", buff_templates),
            (
                "TacticianTotemBuffs",
                r#"{"rows":[{"_row":0,"values":{"ActiveSkill":7,"BuffTemplate":999}}]}"#,
            ),
        ],
        "tactician_unknown_template",
        &["unknown BuffTemplate 999"],
    );
    reject(
        &[
            ("Stats", stats),
            ("BuffDefinitions", buff_defs),
            (
                "BuffTemplates",
                r#"{"rows":[{"_row":0,"values":{"Id":"DeadeyeTailwind","BuffDefinition":5,"Buff_StatValues":[1],"Unknown0":0}}]}"#,
            ),
        ],
        "buff_impl_stat",
        &["buff_impl_stat"],
    );

    // Fail-closed model validation checks on GamePack::from_json_slice.
    {
        let mut bad = serde_json::to_value(&pack).unwrap();
        bad["base_items"][0]["flask_buff_stats"] = json!([["not-a-stat", 18]]);
        let err = pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&bad).unwrap())
            .unwrap_err();
        assert!(err.contains("flask_buff_stats"), "{err}");
    }
    {
        let mut bad = serde_json::to_value(&pack).unwrap();
        bad["base_items"][0]["flask"] = Value::Null;
        let err = pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&bad).unwrap())
            .unwrap_err();
        assert!(err.contains("flask_buff_stats"), "{err}");
    }
    {
        let mut bad = serde_json::to_value(&pack).unwrap();
        bad["skill_sets"][1]["tactician_buff"] = json!("PlayerTacticianRipwireAura");
        let err = pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&bad).unwrap())
            .unwrap_err();
        assert!(err.contains("tactician_buff"), "{err}");
    }
    {
        let mut bad = serde_json::to_value(&pack).unwrap();
        bad["skill_sets"][0]["is_support"] = json!(true);
        let err = pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&bad).unwrap())
            .unwrap_err();
        assert!(err.contains("tactician_buff"), "{err}");
    }
    {
        let mut bad = serde_json::to_value(&pack).unwrap();
        bad["skill_sets"][0]["tactician_buff"] = json!("MissingTemplate");
        let err = pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&bad).unwrap())
            .unwrap_err();
        assert!(err.contains("tactician_buff"), "{err}");
    }
    {
        let mut bad = serde_json::to_value(&pack).unwrap();
        bad["buff_templates"]["ArchonFire"]["stats"] = json!({"unknown_stat": 25});
        let err = pobr_data_model::GamePack::from_json_slice(&serde_json::to_vec(&bad).unwrap())
            .unwrap_err();
        assert!(err.contains("buff_templates"), "{err}");
    }
}
