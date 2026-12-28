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
