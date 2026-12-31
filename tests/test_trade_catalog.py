"""Unit tests for dual-realm Trade2 stat catalog compilation and validation."""

import unittest

from pobr_data.trade_catalog import (
    TRADE_GROUPS,
    canonical_trade_key,
    compile_trade_catalog,
    valid_trade_catalog,
)


class TradeCatalogTests(unittest.TestCase):
    def setUp(self):
        self.game_meta = {
            "game_patch": "1.0.1.2.2",
            "realm": "international",
            "facts_sha256": "a" * 64,
        }
        self.trade_pins = {
            "international": {"sha256": "b" * 64, "bytes": 10},
            "china": {"sha256": "c" * 64, "bytes": 10},
        }

    def test_compile_deduplicates_groups_tracks_per_realm_masks_local_and_tw(self):
        intl = {
            "result": [
                {
                    "id": "explicit",
                    "entries": [
                        {"id": "explicit.stat_3299347043", "text": "# to maximum Life"},
                        {"id": "explicit.stat_4052037485", "text": "# to maximum Energy Shield (Local)"},
                        {"id": "explicit.stat_3418580811|21", "text": "Conquered by Vorana (#)"},
                        {"id": "explicit.stat_57434274", "text": "Area contains #"},
                        {"id": "explicit.stat_57434274", "text": "Map contains #"},
                        {"id": "explicit.forgemarked|11", "text": "Forgemarked #"},
                    ],
                },
                {
                    "id": "fractured",
                    "entries": [
                        {"id": "fractured.stat_3299347043", "text": "# to maximum Life"},
                    ],
                },
                {
                    "id": "desecrated",
                    "entries": [
                        {"id": "desecrated.stat_8816597", "text": "Conquered Attribute Passive Skills #"},
                    ],
                },
                {
                    "id": "pseudo",
                    "entries": [
                        {"id": "pseudo.pseudo_total_life", "text": "+# total maximum Life"},
                    ],
                },
                {
                    "id": "skill",
                    "entries": [
                        {"id": "skill.mana_drain", "text": "Grants Skill: Level # Mana Drain"},
                    ],
                },
                {
                    "id": "sanctum",
                    "entries": [
                        {"id": "sanctum.sanctum_effect_1", "text": "Ignored sanctum stat"},
                    ],
                },
            ]
        }
        cn = {
            "result": [
                {
                    "id": "explicit",
                    "entries": [
                        {"id": "explicit.stat_3299347043", "text": "# 最大生命"},
                        {"id": "explicit.stat_4052037485", "text": "# 能量护盾上限 (区域)"},
                        {"id": "explicit.stat_3418580811|21", "text": "沃拉娜征服 (#)"},
                    ],
                },
                {
                    "id": "pseudo",
                    "entries": [
                        {"id": "pseudo.pseudo_total_life", "text": "+# 合计最大生命"},
                    ],
                },
            ]
        }
        display_tw = {
            "entries": {},
            "templates": {
                "# to maximum life": "{0} 最大生命",
                "# to maximum energy shield": "{0} 最大能量護盾",
            },
        }
        doc = compile_trade_catalog(intl, cn, self.game_meta, self.trade_pins, display_tw)
        self.assertTrue(valid_trade_catalog(doc, self.game_meta, self.trade_pins))
        self.assertEqual(doc["groups"], list(TRADE_GROUPS))
        by_key = {row["k"]: row for row in doc["entries"]}
        self.assertNotIn("sanctum.sanctum_effect_1", by_key)

        # Life exists in explicit+fractured on Intl (1 | 16 = 17), explicit only on CN (1).
        life = by_key["stat_3299347043"]
        self.assertEqual(life["g"], 17)
        self.assertEqual(life["gi"], 17)
        self.assertEqual(life["gc"], 1)
        self.assertEqual(life["tw"], "# 最大生命")

        # Energy Shield is explicit-only in both realms (gi == gc == 1 -> omitted) and local.
        es = by_key["stat_4052037485"]
        self.assertEqual(es["g"], 1)
        self.assertNotIn("gi", es)
        self.assertNotIn("gc", es)
        self.assertEqual(es["l"], 1)
        self.assertEqual(es["tw"], "# 最大能量護盾 (局部)")

        # Duplicate ID keeps alternate text in `a`.
        dup = by_key["stat_57434274"]
        self.assertEqual(dup["en"], "Area contains #")
        self.assertEqual(dup["a"], ["Map contains #"])

        # Pipe option, forgemarked, pseudo, skill all preserved cleanly.
        self.assertEqual(by_key["stat_3418580811|21"]["cn"], "沃拉娜征服 (#)")
        self.assertEqual(by_key["forgemarked|11"]["en"], "Forgemarked #")
        self.assertEqual(by_key["pseudo.pseudo_total_life"]["g"], 1 << 7)
        self.assertEqual(by_key["skill.mana_drain"]["gi"], 1 << 8)
        self.assertEqual(by_key["skill.mana_drain"]["gc"], 0)

    def test_rejects_invalid_keys_and_corrupted_masks(self):
        with self.assertRaises(ValueError):
            canonical_trade_key("explicit", "implicit.stat_1")
        with self.assertRaises(ValueError):
            canonical_trade_key("explicit", "explicit.bad_stat")
        with self.assertRaises(ValueError):
            canonical_trade_key("pseudo", "pseudo.bad")
        with self.assertRaises(ValueError):
            canonical_trade_key("skill", "skill.UPPER")

        base = {
            "meta": {
                "schema_version": 1,
                "game_patch": "1.0.1.2.2",
                "realm": "international",
                "facts_sha256": "a" * 64,
                "trade_intl_sha256": "b" * 64,
                "trade_cn_sha256": "c" * 64,
            },
            "groups": list(TRADE_GROUPS),
            "entries": [{"k": "stat_1", "g": 1, "en": "A"}],
        }
        self.assertTrue(valid_trade_catalog(base, self.game_meta, self.trade_pins))
        # Unsorted or duplicate keys rejected
        self.assertFalse(
            valid_trade_catalog(
                {**base, "entries": [{"k": "stat_2", "g": 1, "en": "B"}, {"k": "stat_1", "g": 1, "en": "A"}]},
                self.game_meta,
                self.trade_pins,
            )
        )
        # gi/gc mismatch with g rejected
        self.assertFalse(
            valid_trade_catalog(
                {**base, "entries": [{"k": "stat_1", "g": 1, "gi": 1, "gc": 2, "en": "A"}]},
                self.game_meta,
                self.trade_pins,
            )
        )
        # Missing both en and cn rejected
        self.assertFalse(
            valid_trade_catalog(
                {**base, "entries": [{"k": "stat_1", "g": 1}]},
                self.game_meta,
                self.trade_pins,
            )
        )
