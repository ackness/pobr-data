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
