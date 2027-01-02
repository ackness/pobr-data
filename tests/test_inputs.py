"""Small offline fixtures for the physical and localization boundaries."""

import io
import json
import struct
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

from pobr_data.bundle import (
    LOCALE_GROUPS,
    LOCALES,
    REQUIRED_PLAYER_BUFF_TEMPLATES,
    _valid_bound_inputs,
    identity,
    verify,
)
from pobr_data.locale import (
    affinity_bonuses,
    description_origins,
    display_rows,
    ensure_recipe_entries,
    keyword_popups,
    localize_selections,
    name_only,
    pair,
    supplement,
    template,
    templates,
    unique_jewel_names,
    unstyle,
)
from pobr_data.native import descriptions, table
from pobr_data.sources import SPECIFIC_SKILL_PREFIX, check, digest, document, validate_locks


class Inputs(unittest.TestCase):
    def test_locked_sources(self):
        tag, asset = identity()
        self.assertEqual(asset, f"pobr-runtime-{tag.removeprefix('data/')}.zip")
        with self.assertRaises(ValueError):
            check(b"same length", {"bytes": 11, "sha256": digest(b"wrong bytes")})

    def test_validate_locks_enforces_specific_skill_csd_parity(self):
        docs = {name: document(name) for name in ("release", "layout", "international", "china")}
        sample = SPECIFIC_SKILL_PREFIX + "abyssal_pact.csd"
        bad_stem = SPECIFIC_SKILL_PREFIX + "../escape.csd"
        pin = {
            "bundle": "Folders/data/00/statdescriptions.bundle.bin",
            "offset": 0,
            "bytes": 1,
            "sha256": "a" * 64,
        }
        cases = [
            # Mismatched specific CSD lock sets between realms
            {**docs, "china": {k: v for k, v in docs["china"].items() if k != sample}},
            # Empty specific CSD set in both realms
            {
                **docs,
                "international": {
                    k: v for k, v in docs["international"].items() if not k.startswith(SPECIFIC_SKILL_PREFIX)
                },
                "china": {k: v for k, v in docs["china"].items() if not k.startswith(SPECIFIC_SKILL_PREFIX)},
            },
            # Unexpected top-level CSD file
            {
                **docs,
                "international": {**docs["international"], "Data/StatDescriptions/unknown.csd": pin},
                "china": {
                    **docs["china"],
                    "Data/StatDescriptions/unknown.csd": {"bytes": 1, "sha256": "a" * 64},
                },
            },
            # Invalid stem under specific skill prefix
            {
                **docs,
                "international": {**docs["international"], bad_stem: pin},
                "china": {**docs["china"], bad_stem: {"bytes": 1, "sha256": "a" * 64}},
            },
        ]
        for mutated in cases:
            with (
                patch("pobr_data.sources.document", side_effect=mutated.__getitem__),
                self.assertRaises(ValueError),
            ):
                validate_locks()

    def test_dat_relative_offsets(self):
        schema = {"width": 24, "fields": {"Name": [0, "string"], "Tags": [8, "i32[]"]}}
        head = struct.pack("<IQQQ", 1, 8, 2, 14)
        data = b"\xbb" * 8 + "a甲\0".encode("utf-16-le") + struct.pack("<ii", -3, 5)
        self.assertEqual(table(head + data, schema), [{"Name": "a甲", "Tags": [-3, 5]}])
        for bad in (head + data[:-1], head + data[1:], head[:4] + bytes(8) + head[12:] + data):
            with self.assertRaises(ValueError):
                table(bad, schema)

    def test_keep_group_units_and_fail_on_truncation(self):
        text = 'description\n1 a\n1\n# "{0}%" divide_by_ten 1\nlang "Traditional Chinese"\n1\n# "{0}%"'
        result = descriptions(text.encode("utf-16"), [None])
        branch = result["records"][0]["groups"][0]["branches"][0]
        self.assertEqual(branch["quantifier_tokens_raw"], ["divide_by_ten", "1"])
        with self.assertRaises(ValueError):
            descriptions(text.rsplit("\n", 1)[0].encode("utf-16"), [None])

    def test_native_id_and_default_text_must_agree(self):
        en = {"Id": "A", "Name": "Rune"}
        cn = {"Id": "A", "Name": "<size:36>{符文}\n<red>{‹1E›}"}
        match = lambda a, b: list(pair([en], [a], [b], "Id", "Name"))
        self.assertEqual(match(en, cn), [("A", "Rune", "符文")])
        self.assertEqual(name_only("符文 ‹0.2E›"), "符文")
        self.assertFalse(match(dict(en, Name="Gem"), cn))
        with self.assertRaises(ValueError):
            match(en, dict(cn, Id="B"))

    def test_unstyle_handles_multiple_rgb_spans_without_greedy_corruption(self):
        self.assertEqual(
            unstyle("附加 <rgb(224,130,86)>{{{0}}} - <rgb(224,130,86)>{{{1}}} [Physical|物理]伤害"),
            "附加 {0} - {1} [Physical|物理]伤害",
        )
        self.assertEqual(
            unstyle("充能上限提高 <rgb(224,130,86)>{{{0}%}}"),
            "充能上限提高 {0}%",
        )
        self.assertEqual(unstyle("<rgb(1, 2, 3)>{普通}"), "普通")
        self.assertEqual(unstyle("<rgb(1,2,3)>{{外 <rgb(4,5,6)>{内} {0}}}"), "外 内 {0}")

    def test_supplement_merges_distinct_cn_variants_without_shifting_display_templates(self):
        intl_csd = (
            "description\n"
            "1 unique_local_flask_uses_no_charges\n"
            '1\n# "Uses no Charges"\n'
            'lang "Simplified Chinese"\n'
            '1\n# "使用时无需能量球"\n'
            "description\n"
            "1 local_max_charges_+%\n"
            '2\n1|# "{0}% increased maximum Charges"\n#|-1 "{0}% reduced maximum Charges" negate 1\n'
            'lang "Simplified Chinese"\n'
            '2\n1|# "能量球上限提高 {0}%"\n#|-1 "能量球上限降低 {0}%" negate 1\n'
            "description\n"
            "2 local_min local_max\n"
            '1\n# # "Adds {0} to {1} Physical Damage"\n'
            'lang "Simplified Chinese"\n'
            '1\n# # "附加 {0} - {1} [Physical|物理]伤害"\n'
            "description\n"
            "1 map_life\n"
            '1\n1|# "{0}% more Monster Life"\n'
            'lang "Simplified Chinese"\n'
            '1\n1|# "怪物生命总增 {0}%"\n'
            "description\n"
            "1 missing_sc_stat\n"
            '1\n1|# "{0:+d}% Chance to Pierce"\n'
        )
        cn_csd = (
            "description\n"
            "1 unique_local_flask_uses_no_charges\n"
            '1\n# "Uses no Charges"\n'
            'lang "Simplified Chinese"\n'
            '1\n# "使用时无需充能"\n'
            "description\n"
            "1 local_max_charges_+%\n"
            '2\n1|# "{0}% increased maximum Charges"\n#|-1 "{0}% reduced maximum Charges" negate 1\n'
            'lang "Simplified Chinese"\n'
            "3\n"
            '63|# "充能上限提高 <rgb(224,130,86)>{{{0}%}}"\n'
            '1|# "充能上限提高 {0}%"\n'
            '#|-1 "充能上限降低 {0}%" negate 1\n'
            "description\n"
            "2 local_min local_max\n"
            '1\n# # "Adds {0} to {1} Physical Damage"\n'
            'lang "Simplified Chinese"\n'
            "2\n"
            '34|51 58|86 "附加 <rgb(224,130,86)>{{{0}}} - <rgb(224,130,86)>{{{1}}} [Physical|物理]伤害"\n'
            '# # "附加 {0} - {1} [Physical|物理]伤害"\n'
            "description\n"
            "1 map_life\n"
            '1\n1|# "{0}% more Monster Life"\n'
            'lang "Simplified Chinese"\n'
            '1\n1|# "■ 怪物生命总增 {0}%"\n'
            "description\n"
            "1 missing_sc_stat\n"
            '1\n1|# "{0:+d}% Chance to Pierce"\n'
            'lang "Simplified Chinese"\n'
            "2\n"
            '12|18 "<rgb(216,190,134)>{{穿透几率 {0:+d}%}}"\n'
            '1|# "穿透几率 {0:+d}%"\n'
        )
        cn_bytes = cn_csd.encode("utf-16")
        rel = "Data/StatDescriptions/stat_descriptions.csd"
        pin = {rel: {"bytes": len(cn_bytes), "sha256": digest(cn_bytes)}}
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            target = root / "china" / rel
            target.parent.mkdir(parents=True)
            target.write_bytes(cn_bytes)

            files_no_merge = {rel: descriptions(intl_csd.encode("utf-16"), (None, "Simplified Chinese"))}
            files_merged = {rel: descriptions(intl_csd.encode("utf-16"), (None, "Simplified Chinese"))}
            with patch("pobr_data.locale.document", return_value=pin):
                supplement(files_no_merge, root)
                supplement(files_merged, root, merge_variants=True)

        by_id = lambda doc: {
            tuple(r["ids"]): [
                (b["condition_tokens_raw"], b["template_raw"])
                for g in r["groups"]
                if g["declared_language"] == "Simplified Chinese"
                for b in g["branches"]
            ]
            for r in doc[rel]["records"]
        }
        no_merge = by_id(files_no_merge)
        merged = by_id(files_merged)

        # Absent SC group is filled and tier-color duplicate collapsed in both modes.
        self.assertEqual(no_merge[("missing_sc_stat",)], [(["1|#"], "穿透几率 {0:+d}%")])
        self.assertEqual(merged[("missing_sc_stat",)], [(["1|#"], "穿透几率 {0:+d}%")])
        # Non-merge mode leaves existing SC groups untouched (display-only skill CSDs).
        self.assertEqual(no_merge[("unique_local_flask_uses_no_charges",)], [(["#"], "使用时无需能量球")])
        # Merge mode preserves intl branch first and appends distinct clean CN branches only.
        self.assertEqual(
            merged[("unique_local_flask_uses_no_charges",)],
            [(["#"], "使用时无需能量球"), (["#"], "使用时无需充能")],
        )
        self.assertEqual(
            merged[("local_max_charges_+%",)],
            [
                (["1|#"], "能量球上限提高 {0}%"),
                (["#|-1"], "能量球上限降低 {0}%"),
                (["1|#"], "充能上限提高 {0}%"),
                (["#|-1"], "充能上限降低 {0}%"),
            ],
        )
        # Tier-color-only duplicate and map-danger marker lines are not appended.
        self.assertEqual(
            merged[("local_min", "local_max")],
            [(["#", "#"], "附加 {0} - {1} [Physical|物理]伤害")],
        )
        self.assertEqual(merged[("map_life",)], [(["1|#"], "怪物生命总增 {0}%")])

        # Display templates and entries remain identical after merging CN variants.
        def compiled(files, lang):
            return [
                {
                    "ids": r["ids"],
                    "branches": [
                        {"conditions": b["condition_tokens_raw"], "template": b["template_raw"]}
                        for b in g["branches"]
                    ],
                }
                for r in files[rel]["records"]
                for g in r["groups"]
                if g["declared_language"] == lang
            ]

        orig_a, orig_b = description_origins(files_no_merge), description_origins(files_merged)
        self.assertEqual(orig_a, orig_b)
        e_a, e_b = {}, {}
        t_a = templates(
            display_rows(compiled(files_no_merge, None), orig_a[None]),
            display_rows(compiled(files_no_merge, "Simplified Chinese"), orig_a["Simplified Chinese"]),
            e_a,
        )
        t_b = templates(
            display_rows(compiled(files_merged, None), orig_b[None]),
            display_rows(compiled(files_merged, "Simplified Chinese"), orig_b["Simplified Chinese"]),
            e_b,
        )
        self.assertEqual(t_a, t_b)
        self.assertEqual(e_a, e_b)
        self.assertEqual(e_b["Uses no Charges"], "使用时无需能量球")

    def test_unique_jewel_names_pairs_by_hash32_and_english_identity(self):
        ref = [
            {"HASH32": 100, "Text": "Grand Spectrum", "Text2": "Grand Spectrum"},
            {"HASH32": 200, "Text": "Controlled Metamorphosis", "Text2": "Controlled Metamorphosis"},
            {"HASH32": 300, "Text": "Other Word", "Text2": "Other Word"},
        ]
        cn_def = [dict(r) for r in ref]
        cn_loc = [
            {"HASH32": 100, "Text": "Grand Spectrum", "Text2": "聚光之石"},
            {"HASH32": 200, "Text": "Controlled Metamorphosis", "Text2": "可控变形 ‹1.6D›"},
            {"HASH32": 300, "Text": "Other Word", "Text2": "其他词"},
        ]
        limits = [{"JewelName": 0, "Limit": 3}, {"JewelName": 1, "Limit": 1}]
        self.assertEqual(
            unique_jewel_names(limits, ref, ref),
            {"Grand Spectrum": "Grand Spectrum", "Controlled Metamorphosis": "Controlled Metamorphosis"},
        )
        self.assertEqual(
            unique_jewel_names(limits, ref, cn_def, cn_loc),
            {"Grand Spectrum": "聚光之石", "Controlled Metamorphosis": "可控变形"},
        )
        # Same-patch English Text mismatch skips that entry fail-closed.
        drifted = [dict(cn_def[0], Text="Renamed"), cn_def[1], cn_def[2]]
        self.assertEqual(
            unique_jewel_names(limits, ref, drifted, cn_loc),
            {"Controlled Metamorphosis": "可控变形"},
        )
        # HASH32 mismatch raises ValueError.
        with self.assertRaises(ValueError):
            unique_jewel_names(limits, ref, cn_def, [dict(cn_loc[0], HASH32=999), cn_loc[1], cn_loc[2]])

    def test_saved_affinity_names_only_extend_decoding(self):
        def row(*names):
            branches = [{"template": name, "conditions": [str(i)]} for i, name in enumerate(names, 1)]
            return {"ids": ["selection"], "branches": branches}

        entries = {"A": "甲", "B": "乙"}
        game = {
            "affinities": {"choices": {"selection": {"1", "2"}}},
            "csd": [row("A", "B")],
        }
        loc = {"csd": [row()]}
        localize_selections(game, loc, entries, {"A": "舊"})
        self.assertEqual(entries["A"], "甲")
        by_name = {b["template"]: b["conditions"] for b in loc["csd"][0]["branches"]}
        self.assertEqual(by_name, {"甲": ["1"], "舊": ["1"], "乙": ["2"]})
        for aliases in ({"A": "乙"}, {"C": "丙"}):
            with self.assertRaises(ValueError):
                localize_selections(game, {"csd": [row()]}, entries, aliases)

    def test_keywords_keep_native_identity_and_only_player_facing_text(self):
        source = {"Id": "A", "Term": "Rune", "Definition": "Gain [Fire] damage."}
        localized = dict(source, Term="符文", Definition="<<Icon>><rgb(1,2,3)>{[Fire|火焰]}\r\n伤害")
        unused = dict(source, Id="B", Term="[DNT-UNUSED] Rune")
        empty = dict(source, Id="C", Definition="")
        rows = [source, unused, empty]
        self.assertEqual(keyword_popups(rows, rows)["A"]["definition"], "Gain Fire damage.")
        self.assertEqual(
            keyword_popups(rows, rows, [localized, dict(localized, Id="B"), empty]),
            {"A": {"term": "符文", "definition": "火焰\n伤害"}},
        )
        with self.assertRaises(ValueError):
            keyword_popups([source], [dict(source, Definition="Different")], [localized])
        with self.assertRaises(ValueError):
            keyword_popups([source], [source], [dict(localized, Id="Other")])
        with self.assertRaises(ValueError):
            keyword_popups(rows, rows, [localized])
        conflicting = [source, dict(source, Id="a")]
        with self.assertRaises(ValueError):
            keyword_popups(conflicting, conflicting)

    def test_affinity_labels_share_ordered_bonuses_and_native_units(self):
        choice = {"tag": 4, "stats": [["life", 60], ["regen", 120]]}
        game = {"affinities": {"tags": {"life": 4}, "choices": {"selection": {"7": choice}}}}
        labels = [
            {
                "ids": ["selection"],
                "branches": [
                    {"conditions": [key], "template": text}
                    for key, text in [("#", "{0}"), ("7", "甲"), ("7", "舊")]
                ],
            }
        ]
        loc = {
            "csd": [
                {"ids": ["life"], "branches": [{"conditions": ["#"], "template": "{0:+d} [Life|生命]"}]},
                {
                    "ids": ["regen"],
                    "branches": [{"conditions": ["1|#"], "template": "{0}%", "units": [[60, 0]]}],
                },
            ]
        }
        self.assertEqual(
            affinity_bonuses(game, loc, labels),
            [{"labels": ["甲", "舊"], "tag": "life", "bonuses": ["+60 生命", "2%"]}],
        )
        with self.assertRaises(ValueError):
            affinity_bonuses(game, loc, [])
        loc["csd"].pop()
        with self.assertRaises(ValueError):
            affinity_bonuses(game, loc, labels)

    def test_ui_roll_indices_follow_english_order(self):
        self.assertEqual(template("{1} to {2}", "{2} 至 {1}"), ("# to #", "{1} 至 {0}"))
        self.assertEqual(template("{:+d} Life", "生命 {:+d}"), ("# life", "生命 {0:+d}"))
        self.assertIsNone(template("{0} to {1}", "{0}"))

    def test_equipment_and_nearby_effects_with_shared_stat_ids_keep_their_own_links(self):
        def lines(*descriptions):
            return [
                {"ids": ["cold_res"], "branches": [{"conditions": ["#"], "template": text}]}
                for text in descriptions
            ]

        en = lines(
            "Nearby Enemies have {0:+d}% to [Cold] Resistance", "{0:+d}% to [Resistances|Cold Resistance]"
        )
        cn = lines("周围敌人的[Cold|冰霜]抗性 {0:+d}%", "[Resistances|冰霜抗性] {0:+d}%")
        localized = templates(en, cn, {})
        self.assertEqual(localized["#% to cold resistance"], "冰霜抗性 {0:+d}%")
        self.assertEqual(localized["nearby enemies have #% to cold resistance"], "周围敌人的冰霜抗性 {0:+d}%")
        self.assertEqual(templates(en, cn[:1], {}), {})
        self.assertEqual(templates(en[1:], cn, {}), {})
        self.assertEqual(templates(en[1:], cn[1:] * 2, {}), {"#% to cold resistance": "冰霜抗性 {0:+d}%"})

    def test_traditional_variants_in_one_record_keep_the_first_matching_description(self):
        def row(*texts):
            return {
                "ids": ["slow"],
                "branches": [
                    {"conditions": ["#|-1"], "units": [[-1, 0]], "template": text} for text in texts
                ],
            }

        english = row("Enemies in your [Presence] are [Slow|Slowed] by {0}%")
        traditional = row(
            "處於你的[Presence|存在範圍]中的敵人會被[Slow|減緩]{0}%",
            "處於你的[Presence|存在範圍]中的敵人[Slow|行動速度]降低 {0}%",
        )
        self.assertEqual(
            templates([english], [traditional], {}),
            {"enemies in your presence are slowed by #%": "處於你的存在範圍中的敵人會被減緩{0}%"},
        )

    def test_missing_localized_groups_cannot_shift_other_records_between_files(self):
        def record(*languages):
            return {"ids": ["effect"], "groups": [{"declared_language": lang} for lang in languages]}

        def row(label):
            return {"ids": ["effect"], "branches": [{"conditions": ["#"], "template": label}]}

        origins = description_origins(
            {
                "items": {"records": [record(None, "tw"), record(None)]},
                "auras": {"records": [record(None)]},
            }
        )
        english = [row("Aura"), row("Item"), row("Passive")]
        entries = {}
        templates(display_rows(english, origins[None]), display_rows([row("裝備")], origins["tw"]), entries)
        self.assertEqual(entries, {"Item": "裝備"})
        with self.assertRaises(ValueError):
            list(display_rows(english[:-1], origins[None]))
        with self.assertRaisesRegex(ValueError, "identity"):
            list(display_rows([dict(row("Other"), ids=["different"])], origins["tw"]))

    def test_schema_two_archives_and_current_publication_have_distinct_help_requirements(self):
        pin = document("release")
        meta = {
            "game_patch": pin["game_patch"],
            "realm": "international",
            "facts_sha256": "a" * 64,
            "schema_version": 18,
        }
        sheet = "sheets/test.webp"
        art = {
            **meta,
            "official_tree_revision": pin["tree"]["commit"],
            "sheets": {"a": {"file": sheet, "url": "/data/art/" + sheet, "bytes": 1, "sha256": digest(b"a")}},
        }

        trade_doc = {
            "meta": {
                "schema_version": 1,
                "game_patch": meta["game_patch"],
                "realm": meta["realm"],
                "facts_sha256": meta["facts_sha256"],
                "trade_intl_sha256": pin["trade"]["international"]["sha256"],
                "trade_cn_sha256": pin["trade"]["china"]["sha256"],
            },
            "groups": [
                "explicit",
                "implicit",
                "enchant",
                "rune",
                "fractured",
                "desecrated",
                "crafted",
                "pseudo",
                "skill",
            ],
            "entries": [{"k": "stat_3299347043", "g": 1, "en": "# to maximum Life", "cn": "# 最大生命"}],
        }

        def archive(
            help_langs,
            skill_langs=(),
            specific_langs=(),
            *,
            monster_experience=100,
            legacy_monsters=False,
            skill_override=None,
            specific_override=None,
            jewel_name_langs=(),
            jewel_name_override=None,
            mods=None,
            skill_sets=None,
            passives=None,
            game_passives=None,
            base_items=None,
            catalog_bases=None,
            item_classes=None,
            extra_constants=None,
            item_granted_skills=None,
            jewel_limits=None,
            unique_mods=None,
            buff_templates=None,
            display_entries=None,
            trade_catalog=trade_doc,
        ):
            buf = io.BytesIO()
            default_passives = [
                {
                    "id": 10,
                    "kind": "notable",
                    "key": "notable_a",
                    "name": "Cataclysm",
                    "x": 0.0,
                    "y": 0.0,
                    "recipe": ["Liquid Envy", "Diluted Liquid Ire", "Potent Liquid Contempt"],
                    "unlock_constraint": {"ascendancy": "Druid1", "nodes": [5571]},
                }
            ]
            default_game_passives = [
                {
                    "graph_id": 10,
                    "unlock_constraint": {"ascendancy": "Druid1", "nodes": [5571]},
                }
            ]
            default_bases = [
                {"id": "Metadata/Items/Armours/BodyArmours/FourBody1", "max_sockets": 2},
                {"id": "Metadata/Items/Rings/FourRingUnique1", "hidden": True},
                {
                    "id": "Metadata/Items/Flasks/FourCharm11",
                    "flask": {
                        "max_charges": 80,
                        "charges_used": 80,
                        "duration_ms": 4000,
                        "life": 0,
                        "mana": 0,
                    },
                    "flask_buff_stats": [["base_cold_damage_resistance_%", 18]],
                },
            ]
            default_buff_templates = {
                name: {"duration": 10.0, "stats": {"base_cold_damage_resistance_%": 25}}
                for name in REQUIRED_PLAYER_BUFF_TEMPLATES
            }
            default_buff_templates["WildwoodEmpowermentThawing"] = {
                "duration": 0.0,
                "stats": {"base_cold_damage_resistance_%": 75},
            }
            default_buff_templates["PlayerTacticianRipwireAura"] = {
                "duration": 0.0,
                "stats": {"base_cold_damage_resistance_%": 20},
            }
            default_entries = {
                "Liquid Envy": "液化嫉妒",
                "Diluted Liquid Ire": "稀释的液化愤怒",
                "Potent Liquid Contempt": "强效的液化轻蔑",
            }
            affinities_doc = {"tags": {"cold": 2, "resistance": 4}, "choices": {"a": {"1": {}}}}
            if unique_mods is None:
                affinities_doc["unique_mods"] = [
                    {"stats": [["base_cold_damage_resistance_%", 20, 30]], "tags": 6}
                ]
            elif unique_mods is not False:
                affinities_doc["unique_mods"] = unique_mods
            game_doc = {
                "meta": meta,
                "monster_varieties": [{"experience_mult": monster_experience}],
                "base_skill_effects": {"Bound": "SparkPlayer"},
                "stats": [{"id": "base_cold_damage_resistance_%"}],
                "affinities": affinities_doc,
                "mods": [{"id": "IncursionArm3", "affinity_tags": 2}] if mods is None else mods,
                "skill_sets": (
                    [
                        {
                            "effect_id": "SparkPlayer",
                            "is_primary": True,
                            "alternate_quality_stats": [["base_number_of_projectiles", 150]],
                            "gem_families": ["FreshClip"],
                            "tactician_buff": "PlayerTacticianRipwireAura",
                        },
                        {"effect_id": "Bound", "is_primary": True, "alternate_quality_stats": []},
                    ]
                    if skill_sets is None
                    else skill_sets
                ),
                "passives": default_game_passives if game_passives is None else game_passives,
                "base_items": default_bases if base_items is None else base_items,
            }
            if legacy_monsters:
                del game_doc["base_skill_effects"]
                game_doc["monster_varieties"] = [{}]
            if buff_templates is None:
                game_doc["buff_templates"] = default_buff_templates
            elif buff_templates is not False:
                game_doc["buff_templates"] = buff_templates
            if item_classes is None:
                game_doc["item_classes"] = {
                    "24": {"id": "Body Armour", "name": "Body Armours", "max_sockets": 2}
                }
            elif item_classes is not False:
                game_doc["item_classes"] = item_classes
            if extra_constants is None:
                game_doc["extra_constants"] = {"ImpalePercentage": 0.3}
            elif extra_constants is not False:
                game_doc["extra_constants"] = extra_constants
            if item_granted_skills is None:
                game_doc["item_granted_skills"] = {
                    "WeaponGrantedChaosboltPlayer": {
                        "base_items": ["Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1"]
                    }
                }
            elif item_granted_skills is not False:
                game_doc["item_granted_skills"] = item_granted_skills
            if jewel_limits is None:
                game_doc["jewel_limits"] = {
                    "Grand Spectrum": {"limit": 3},
                    "local_is_alternate_tree_jewel": {"limit": 1, "group": "Historic"},
                }
            elif jewel_limits is not False:
                game_doc["jewel_limits"] = jewel_limits
            with zipfile.ZipFile(buf, "w") as z:
                z.writestr("art/manifest.json", json.dumps(art))
                z.writestr("art/" + sheet, b"a")
                z.writestr("game-pack.json", json.dumps(game_doc))
                z.writestr(
                    "ui-catalog.json",
                    json.dumps(
                        {
                            "meta": dict(meta, schema_version=1),
                            "passives": default_passives if passives is None else passives,
                            "bases": default_bases if catalog_bases is None else catalog_bases,
                        }
                    ),
                )
                z.writestr("socketables.json", '{"items":[1]}')
                z.writestr("craft-mods.json", '{"pools":[1]}')
                if trade_catalog is not None:
                    z.writestr("trade-catalog.json", json.dumps(trade_catalog))
                for lang in LOCALES:
                    loc = {
                        "meta": dict(meta, schema_version=2, lang=lang),
                        "base_items": {"a": "x"},
                        "csd": [1],
                    }
                    if lang in help_langs:
                        loc.update(
                            keywords={"a": {"term": "A", "definition": "B"}},
                            affinity_bonuses=[{"labels": ["a"], "tag": "life", "bonuses": ["+1"]}],
                        )
                    if lang in skill_langs:
                        loc["skill_csd"] = (
                            skill_override(lang)
                            if skill_override
                            else [
                                {
                                    "ids": ["skill_stat"],
                                    "lang": LOCALE_GROUPS[lang],
                                    "branches": [{"conditions": ["#"], "template": "Line {0}"}],
                                }
                            ]
                        )
                    if lang in specific_langs:
                        loc["specific_skill_csd"] = (
                            specific_override(lang)
                            if specific_override
                            else {
                                "ball_lightning/statset_1": [
                                    {
                                        "ids": ["specific_stat"],
                                        "lang": LOCALE_GROUPS[lang],
                                        "branches": [{"conditions": ["#"], "template": "Specific {0}"}],
                                    }
                                ]
                            }
                        )
                    if lang in jewel_name_langs:
                        default_jewel_names = {
                            "en": {"Grand Spectrum": "Grand Spectrum"},
                            "zh-CN": {"Grand Spectrum": "聚光之石"},
                            "zh-TW": {"Grand Spectrum": "巨光譜"},
                        }[lang]
                        loc["unique_jewel_names"] = (
                            jewel_name_override(lang) if jewel_name_override else default_jewel_names
                        )
                    z.writestr(f"locale-{lang}.json", json.dumps(loc))
                    if lang != "en":
                        entries = default_entries if display_entries is None else display_entries
                        z.writestr(
                            f"display-{lang}.json",
                            json.dumps({"entries": entries, "templates": {"a": "b"}}),
                        )
            return buf

        with self.assertRaisesRegex(ValueError, "monster experience"):
            verify(archive([], legacy_monsters=True), current=True)
        game = {
            "monster_varieties": [{"experience_mult": 115}],
            "base_skill_effects": {"Bound": "Original"},
            "skill_sets": [
                {"effect_id": "Bound", "is_primary": True},
                {"effect_id": "Original", "is_primary": True},
            ],
        }
        self.assertTrue(_valid_bound_inputs(game, required=True))
        for key in ("monster_varieties", "base_skill_effects"):
            self.assertFalse(_valid_bound_inputs({k: v for k, v in game.items() if k != key}, required=False))
        for link in ({"Bound": "Unknown"}, {"Bound": "Bound"}, {"Bound": "Original", "Original": "Bound"}):
            self.assertFalse(_valid_bound_inputs(dict(game, base_skill_effects=link), required=False))
        for flag in ({"is_primary": 1}, {"is_primary": False}, {"is_support": True}):
            game["skill_sets"][1] = {"effect_id": "Original", "is_primary": True, **flag}
            self.assertFalse(_valid_bound_inputs(game, required=False))
        for value in (True, 0, None, -1, 2**31):
            with self.assertRaisesRegex(ValueError, "monster experience"):
                verify(archive([], monster_experience=value))
        self.assertEqual(verify(archive([])), meta)
        self.assertEqual(verify(archive(LOCALES)), meta)
        self.assertEqual(verify(archive(LOCALES, LOCALES)), meta)
        self.assertEqual(verify(archive(LOCALES, LOCALES, LOCALES)), meta)
        self.assertEqual(
            verify(archive(LOCALES, LOCALES, LOCALES, jewel_name_langs=LOCALES), current=True), meta
        )
        with self.assertRaisesRegex(ValueError, "locale"):
            verify(archive([]), current=True)
        with self.assertRaisesRegex(ValueError, "locale"):
            verify(archive(LOCALES), current=True)
        with self.assertRaisesRegex(ValueError, "specific"):
            verify(archive(LOCALES, LOCALES), current=True)
        with self.assertRaisesRegex(ValueError, "unique jewel names"):
            verify(archive(LOCALES, LOCALES, LOCALES), current=True)
        with self.assertRaisesRegex(ValueError, "unique jewel names"):
            verify(archive(LOCALES, LOCALES, LOCALES, jewel_name_langs=["en"]))
        with self.assertRaisesRegex(ValueError, "locale"):
            verify(archive(["zh-TW"]))
        with self.assertRaisesRegex(ValueError, "skill"):
            verify(archive(LOCALES, ["en"]))
        with self.assertRaisesRegex(ValueError, "specific"):
            verify(archive(LOCALES, LOCALES, ["en"]))
        for bad_jewels in (
            lambda _lang: {},
            lambda _lang: {"Unknown Jewel": "未知"},
            lambda _lang: {"Grand Spectrum": "  "},
            lambda _lang: {"Grand Spectrum": " 聚光之石 "},
            lambda lang: {} if lang == "en" else {"Grand Spectrum": "聚光之石"},
        ):
            with self.assertRaisesRegex(ValueError, "unique jewel names"):
                verify(
                    archive(
                        LOCALES,
                        LOCALES,
                        LOCALES,
                        jewel_name_langs=LOCALES,
                        jewel_name_override=bad_jewels,
                    ),
                    current=True,
                )
        for bad in (
            lambda _lang: [],
            lambda lang: [{"ids": ["s"], "lang": LOCALE_GROUPS[lang], "branches": []}],
            lambda _lang: [
                {"ids": ["s"], "lang": "Wrong", "branches": [{"conditions": ["#"], "template": "x"}]}
            ],
            lambda lang: [
                {
                    "ids": ["s"],
                    "lang": LOCALE_GROUPS[lang],
                    "branches": [{"conditions": ["#", "#"], "template": "x"}],
                }
            ],
            lambda lang: [
                {
                    "ids": ["s"],
                    "lang": LOCALE_GROUPS[lang],
                    "branches": [{"conditions": ["#"], "template": "x", "units": [[0, 0]]}],
                }
            ],
        ):
            with self.assertRaisesRegex(ValueError, "skill"):
                verify(archive(LOCALES, LOCALES, LOCALES, skill_override=bad), current=True)
        for bad_specific in (
            lambda _lang: {},
            lambda _lang: [],
            lambda lang: {
                "../escape": [
                    {
                        "ids": ["s"],
                        "lang": LOCALE_GROUPS[lang],
                        "branches": [{"conditions": ["#"], "template": "x"}],
                    }
                ]
            },
            lambda lang: {
                "/leading": [
                    {
                        "ids": ["s"],
                        "lang": LOCALE_GROUPS[lang],
                        "branches": [{"conditions": ["#"], "template": "x"}],
                    }
                ]
            },
            lambda lang: {
                "UpperCase": [
                    {
                        "ids": ["s"],
                        "lang": LOCALE_GROUPS[lang],
                        "branches": [{"conditions": ["#"], "template": "x"}],
                    }
                ]
            },
            lambda _lang: {"abyssal_pact": []},
            lambda _lang: {
                "abyssal_pact": [
                    {"ids": ["s"], "lang": "Wrong", "branches": [{"conditions": ["#"], "template": "x"}]}
                ]
            },
        ):
            with self.assertRaisesRegex(ValueError, "specific"):
                verify(archive(LOCALES, LOCALES, LOCALES, specific_override=bad_specific), current=True)
        # Older archives without newer optional metadata still pass plain verify.
        self.assertEqual(
            verify(
                archive(
                    LOCALES,
                    LOCALES,
                    LOCALES,
                    mods=[{"id": "Legacy"}],
                    legacy_monsters=True,
                    skill_sets=[{}],
                    passives=[{"id": 10}],
                    game_passives=[{"graph_id": 10}],
                    base_items=[{"id": "LegacyBase"}],
                    catalog_bases=[{"id": "LegacyBase"}],
                    item_classes=False,
                    extra_constants=False,
                    item_granted_skills=False,
                    jewel_limits=False,
                    unique_mods=False,
                    buff_templates=False,
                    trade_catalog=None,
                )
            ),
            meta,
        )
        base_buff_templates = {
            **{
                name: {"duration": 10.0, "stats": {"base_cold_damage_resistance_%": 25}}
                for name in REQUIRED_PLAYER_BUFF_TEMPLATES
            },
            "WildwoodEmpowermentThawing": {
                "duration": 0.0,
                "stats": {"base_cold_damage_resistance_%": 75},
            },
            "PlayerTacticianRipwireAura": {
                "duration": 0.0,
                "stats": {"base_cold_damage_resistance_%": 20},
            },
        }
        with self.assertRaisesRegex(ValueError, "buff_templates"):
            verify(
                archive(LOCALES, LOCALES, LOCALES, jewel_name_langs=LOCALES, buff_templates={}),
                current=True,
            )
        for bad_buffs in (
            {k: v for k, v in base_buff_templates.items() if k != "DeadeyeTailwind"},
            {k: v for k, v in base_buff_templates.items() if k != "WildwoodEmpowermentThawing"},
            {"ArchonElemental": {"duration": -1.0, "stats": {"base_cold_damage_resistance_%": 25}}},
            {"ArchonElemental": {"duration": 10.0, "stats": {}}},
            {"ArchonElemental": {"duration": 10.0, "stats": {"unknown": 25}}},
            {"ArchonElemental": {"duration": 10.0, "stats": {"base_cold_damage_resistance_%": 0}}},
        ):
            with self.assertRaisesRegex(ValueError, "buff_templates"):
                verify(
                    archive(
                        LOCALES,
                        LOCALES,
                        LOCALES,
                        jewel_name_langs=LOCALES,
                        buff_templates=bad_buffs,
                    ),
                    current=True,
                )
        for bad_charm_bases in (
            [
                {"id": "Metadata/Items/Armours/BodyArmours/FourBody1", "max_sockets": 2},
                {"id": "Metadata/Items/Rings/FourRingUnique1", "hidden": True},
                {
                    "id": "Metadata/Items/Flasks/FourCharm11",
                    "flask": {
                        "max_charges": 80,
                        "charges_used": 80,
                        "duration_ms": 4000,
                        "life": 0,
                        "mana": 0,
                    },
                },
            ],
            [
                {"id": "Metadata/Items/Armours/BodyArmours/FourBody1", "max_sockets": 2},
                {"id": "Metadata/Items/Rings/FourRingUnique1", "hidden": True},
                {
                    "id": "Metadata/Items/Flasks/FourCharm11",
                    "flask": {
                        "max_charges": 80,
                        "charges_used": 80,
                        "duration_ms": 4000,
                        "life": 0,
                        "mana": 0,
                    },
                    "flask_buff_stats": [["not-a-stat", 18]],
                },
            ],
            [
                {
                    "id": "Metadata/Items/Armours/BodyArmours/FourBody1",
                    "max_sockets": 2,
                    "flask_buff_stats": [["base_cold_damage_resistance_%", 18]],
                },
                {"id": "Metadata/Items/Rings/FourRingUnique1", "hidden": True},
            ],
        ):
            with self.assertRaisesRegex(ValueError, "flask_buff_stats"):
                verify(
                    archive(
                        LOCALES,
                        LOCALES,
                        LOCALES,
                        jewel_name_langs=LOCALES,
                        base_items=bad_charm_bases,
                    ),
                    current=True,
                )
        for bad_tactician in (
            [
                {
                    "effect_id": "SparkPlayer",
                    "is_primary": True,
                    "alternate_quality_stats": [["base_number_of_projectiles", 150]],
                    "gem_families": ["FreshClip"],
                }
            ],
            [
                {
                    "effect_id": "SparkPlayer",
                    "is_primary": False,
                    "alternate_quality_stats": [["base_number_of_projectiles", 150]],
                    "gem_families": ["FreshClip"],
                    "tactician_buff": "PlayerTacticianRipwireAura",
                }
            ],
            [
                {
                    "effect_id": "SparkPlayer",
                    "is_primary": True,
                    "is_support": True,
                    "alternate_quality_stats": [["base_number_of_projectiles", 150]],
                    "gem_families": ["FreshClip"],
                    "tactician_buff": "PlayerTacticianRipwireAura",
                }
            ],
            [
                {
                    "effect_id": "SparkPlayer",
                    "is_primary": True,
                    "alternate_quality_stats": [["base_number_of_projectiles", 150]],
                    "gem_families": ["FreshClip"],
                    "tactician_buff": "MissingBuff",
                }
            ],
        ):
            with self.assertRaisesRegex(ValueError, "tactician_buff"):
                verify(
                    archive(
                        LOCALES,
                        LOCALES,
                        LOCALES,
                        jewel_name_langs=LOCALES,
                        skill_sets=bad_tactician,
                    ),
                    current=True,
                )
        with self.assertRaisesRegex(ValueError, "unique_mods"):
            verify(
                archive(LOCALES, LOCALES, LOCALES, jewel_name_langs=LOCALES, unique_mods=False),
                current=True,
            )
        for bad_unique_mods in (
            [],
            [{"stats": [], "tags": 2}],
            [{"stats": [["   ", 1, 2]], "tags": 2}],
            [{"stats": [[" base_cold_damage_resistance_%", 1, 2]], "tags": 2}],
            [{"stats": [["not-a-stat", 1, 2]], "tags": 2}],
            [{"stats": [["base_cold_damage_resistance_%", 10, 5]], "tags": 2}],
            [{"stats": [["base_cold_damage_resistance_%", 1, 2]], "tags": 8}],
            [{"stats": [["base_cold_damage_resistance_%", True, 2]], "tags": 2}],
        ):
            with self.assertRaisesRegex(ValueError, "unique_mods"):
                verify(
                    archive(
                        LOCALES,
                        LOCALES,
                        LOCALES,
                        jewel_name_langs=LOCALES,
                        unique_mods=bad_unique_mods,
                    ),
                    current=True,
                )
        with self.assertRaisesRegex(ValueError, "gem_families"):
            verify(
                archive(
                    LOCALES,
                    LOCALES,
                    LOCALES,
                    skill_sets=[{"effect_id": "SparkPlayer", "alternate_quality_stats": [["s", 100]]}],
                ),
                current=True,
            )
        with self.assertRaisesRegex(ValueError, "unlock_constraint"):
            verify(archive(LOCALES, LOCALES, LOCALES, game_passives=[{"graph_id": 10}]), current=True)
        with self.assertRaisesRegex(ValueError, "base item metadata"):
            verify(archive(LOCALES, LOCALES, LOCALES, base_items=[{"id": "A"}]), current=True)
        with self.assertRaisesRegex(ValueError, "item_classes"):
            verify(archive(LOCALES, LOCALES, LOCALES, item_classes=False), current=True)
        with self.assertRaisesRegex(ValueError, "extra_constants"):
            verify(archive(LOCALES, LOCALES, LOCALES, extra_constants=False), current=True)
        with self.assertRaisesRegex(ValueError, "item_granted_skills"):
            verify(archive(LOCALES, LOCALES, LOCALES, item_granted_skills=False), current=True)
        with self.assertRaisesRegex(ValueError, "jewel_limits"):
            verify(
                archive(LOCALES, LOCALES, LOCALES, jewel_limits={"Grand Spectrum": {"limit": 3}}),
                current=True,
            )
        with self.assertRaisesRegex(ValueError, "passive recipes"):
            verify(archive(LOCALES, LOCALES, LOCALES, passives=[{"id": 10}]), current=True)
        for bad_passives in (
            [{"id": 10, "recipe": []}],
            [{"id": 10, "recipe": ["Liquid Envy", "Diluted Liquid Ire"]}],
            [{"id": 10, "recipe": ["Liquid Envy", "", "Diluted Liquid Ire"]}],
            [{"id": 10, "recipe": [" Liquid Envy", "Diluted Liquid Ire", "Potent Liquid Contempt"]}],
            [{"id": 10, "recipe": ["Liquid Envy", 2, "Diluted Liquid Ire"]}],
        ):
            with self.assertRaisesRegex(ValueError, "passive recipes"):
                verify(archive(LOCALES, LOCALES, LOCALES, passives=bad_passives))
        with self.assertRaisesRegex(ValueError, "passive recipe translations"):
            verify(
                archive(LOCALES, LOCALES, LOCALES, display_entries={"Liquid Envy": "液化嫉妒"}),
                current=True,
            )
        with self.assertRaisesRegex(ValueError, "trade catalog"):
            verify(
                archive(LOCALES, LOCALES, LOCALES, jewel_name_langs=LOCALES, trade_catalog=None),
                current=True,
            )
        with self.assertRaisesRegex(ValueError, "trade catalog"):
            verify(
                archive(LOCALES, LOCALES, LOCALES, jewel_name_langs=LOCALES, trade_catalog={}),
                current=True,
            )
        for bad_mods in (
            [],
            [{"id": "Legacy"}],
            [{"id": "ZeroOnly", "affinity_tags": 0}],
            [{"id": "A", "affinity_tags": 1}, {"id": "B"}],
            [{"id": "BoolTag", "affinity_tags": True}],
        ):
            with self.assertRaisesRegex(ValueError, "affinity_tags"):
                verify(archive(LOCALES, LOCALES, LOCALES, mods=bad_mods), current=True)
        for bad_sets in (
            [],
            [{"effect_id": "SparkPlayer"}],
            [{"effect_id": "SparkPlayer", "alternate_quality_stats": []}],
            [{"effect_id": "SparkPlayer", "alternate_quality_stats": [["", 100]]}],
            [{"effect_id": "SparkPlayer", "alternate_quality_stats": [["stat", True]]}],
            [{"effect_id": "SparkPlayer", "alternate_quality_stats": [["stat", 2**31]]}],
        ):
            with self.assertRaisesRegex(ValueError, "alternate_quality_stats"):
                verify(archive(LOCALES, LOCALES, LOCALES, skill_sets=bad_sets), current=True)

    def test_ensure_recipe_entries_fills_missing_currency_translations_and_fails_closed(self):
        catalog = {"passives": [{"id": 1, "recipe": ["Liquid Envy", "Diluted Liquid Ire", "Liquid Envy"]}]}
        en_bases = {
            "Metadata/Items/Currency/DistilledEmotion1": "Diluted Liquid Ire",
            "Metadata/Items/Currency/DistilledEmotion5": "Liquid Envy",
            "Metadata/Items/Amulets/Other": "Liquid Envy",
        }
        loc_bases = {
            "Metadata/Items/Currency/DistilledEmotion1": "稀释的液化愤怒",
            "Metadata/Items/Currency/DistilledEmotion5": "液化嫉妒",
            "Metadata/Items/Amulets/Other": "其他",
        }
        entries = {"Diluted Liquid Ire": "稀释的液化愤怒", "Liquid Envy": "   "}
        ensure_recipe_entries(catalog, en_bases, loc_bases, entries, "zh-CN")
        self.assertEqual(entries["Liquid Envy"], "液化嫉妒")

        with self.assertRaisesRegex(ValueError, "missing or ambiguous"):
            ensure_recipe_entries(catalog, en_bases, {}, {}, "zh-CN")
        with self.assertRaisesRegex(ValueError, "missing or ambiguous"):
            ensure_recipe_entries(
                catalog,
                en_bases,
                {**loc_bases, "Metadata/Items/Currency/DistilledEmotion5": "   "},
                {"Diluted Liquid Ire": "稀释的液化愤怒"},
                "zh-CN",
            )
        with self.assertRaisesRegex(ValueError, "missing or ambiguous"):
            ensure_recipe_entries(
                catalog,
                {**en_bases, "Metadata/Items/Currency/DistilledEmotion5Alt": "Liquid Envy"},
                {**loc_bases, "Metadata/Items/Currency/DistilledEmotion5Alt": "冲突"},
                {"Diluted Liquid Ire": "稀释的液化愤怒"},
                "zh-CN",
            )

    def test_required_player_buff_templates_match_rust_compiler(self):
        import re

        src = Path("crates/pack/src/domains/buffs.rs").read_text(encoding="utf-8")
        m = re.search(r"const PLAYER_BUFF_TEMPLATES: &\[&str\] = &\[(.*?)\];", src, re.DOTALL)
        self.assertIsNotNone(m)
        rust_ids = tuple(re.findall(r'"([^"]+)"', m.group(1)))
        self.assertEqual(REQUIRED_PLAYER_BUFF_TEMPLATES, rust_ids)

    def test_incomplete_archives_are_rejected(self):
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as archive:
            archive.writestr("../game-pack.json", "{}")
        with self.assertRaises(ValueError):
            verify(buf)
