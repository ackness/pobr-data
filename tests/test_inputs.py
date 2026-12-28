"""Small offline fixtures for the physical and localization boundaries."""

import io
import struct
import unittest
import zipfile

from pobr_data.bundle import identity, verify
from pobr_data.locale import localize_selections, name_only, pair, template
from pobr_data.native import descriptions, table
from pobr_data.sources import check, digest


class Inputs(unittest.TestCase):
    def test_locked_sources(self):
        tag, asset = identity()
        self.assertEqual(asset, f"pobr-runtime-{tag.removeprefix('data/')}.zip")
        with self.assertRaises(ValueError):
            check(b"same length", {"bytes": 11, "sha256": digest(b"wrong bytes")})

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

    def test_ui_roll_indices_follow_english_order(self):
        self.assertEqual(template("{1} to {2}", "{2} 至 {1}"), ("# to #", "{1} 至 {0}"))
        self.assertEqual(template("{:+d} Life", "生命 {:+d}"), ("# life", "生命 {0:+d}"))
        self.assertIsNone(template("{0} to {1}", "{0}"))

    def test_incomplete_archives_are_rejected(self):
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as archive:
            archive.writestr("../game-pack.json", "{}")
        with self.assertRaises(ValueError):
            verify(buf)
