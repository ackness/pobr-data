"""Materialize recipe pools and socketable descriptions for the browser."""

import collections
import json

from .locale import format_csd, index_csd, template_for_ids, write


def build_crafting(tables, data_dir, locales):
    lp_en, lp_cn, lp_tw = (locales[k] for k in ("en", "zh-CN", "zh-TW"))
    classes = tables["ItemClasses"]
    two_handed = {r["ItemClass"] for r in tables["WieldableClasses"] if r["TwoWeaponSlots"]}
    bits = tables["BaseItemTypes"]

    csd_en = index_csd(lp_en)
    csd_cn = index_csd(lp_cn)
    csd_tw = index_csd(lp_tw)

    stat_id_by_row = [r["Id"] for r in tables["Stats"]]
    tag_id_by_row = [r["Id"] for r in tables["Tags"]]

    # Item class flags identify martial weapons (0), melee weapons (2) and armour (5).
    # The first matching spawn weight wins, including zero-weight exclusions.
    def base_tags(base):
        item = base_rows[base["id"]]
        cls = classes[item["ItemClass"]]
        kind = cls["Id"].lower().replace(" ", "_").removeprefix("one_hand_").removeprefix("two_hand_")
        flags = cls["ItemClassFlags"]
        names = {tag_id_by_row[t] for t in item["Tags"]}
        names.update(("default", base["slot_group"], kind.removesuffix("tool")))
        if 5 in flags:
            names.add("armour")
        if 0 in flags:
            names.update(
                ("weapon", "two_hand_weapon" if item["ItemClass"] in two_handed else "one_hand_weapon")
            )
            if 2 not in flags:
                names.add("ranged")
        return frozenset(names)

    def craft_line(csd, ids, values):
        combined = template_for_ids(csd, ids, values)
        if combined:
            return combined
        parts, units = [], []
        for i, (key, value) in enumerate(zip(ids, values)):
            result = template_for_ids(csd, [key], [value])
            if not result:
                return None
            text, scales = result
            parts.append(text.replace("{0", "{" + str(i)))
            units.extend(scales or [[1, 0]])
        return "\n".join(parts), units

    profiles = collections.defaultdict(list)
    base_rows = {r["Id"]: r for r in bits}
    for base in json.loads((data_dir / "ui-catalog.json").read_bytes())["bases"]:
        profiles[base_tags(base)].append(base["id"])

    pools = [collections.defaultdict(list) for _ in profiles]
    labels, crafts, grouped = {}, {}, collections.defaultdict(list)
    for v in tables["Mods"]:
        gen = v["GenerationType"]
        if v["Domain"] != 1 or gen not in (1, 2):
            continue
        weights = [
            (tag_id_by_row[t], w) for t, w in zip(v["SpawnWeight_Tags"], v["SpawnWeight_Values"], strict=True)
        ]
        eligible = [
            pool for tags, pool in zip(profiles, pools) if next((w for t, w in weights if t in tags), 0) > 0
        ]
        if not eligible:
            continue
        slots = [f"Stat{i}" for i in range(1, 7) if v.get(f"Stat{i}") is not None]
        ids = tuple(stat_id_by_row[v[s]] for s in slots)
        if not ids:
            continue
        ranges = tuple(tuple(sorted((v[s + "Min"], v[s + "Max"]))) for s in slots)
        values = [hi for lo, hi in ranges]
        en = craft_line(csd_en, ids, values)
        if not en:
            continue

        def localized(csd, ids=ids, values=values, en=en):
            other = craft_line(csd, ids, values)
            return other[0] if other and other[1] == en[1] else en[0]

        template = (en[0], localized(csd_cn), localized(csd_tw), tuple(map(tuple, en[1])))
        label = labels.setdefault(template, len(labels))
        tags = tuple(tag_id_by_row[t] for t in v["ImplicitTags"])
        group = ("P" if gen == 1 else "S", ids, tuple(v["Families"]))
        for pool in eligible:
            pool[group].append((v["Level"] or 1, ranges, label, tags))

    for bases, pool in zip(profiles.values(), pools):
        entries = []
        for (side, ids, _family), rows in sorted(pool.items()):
            tiers = tuple(sorted({r[:3] for r in rows}, reverse=True))
            tags = tuple(sorted({tag for r in rows for tag in r[3]}))
            key = (side, ids, tags, tiers)
            entries.append(crafts.setdefault(key, len(crafts)))
        if entries:
            grouped[tuple(entries)].extend(bases)

    write(
        data_dir / "craft-mods.json",
        {"labels": list(labels), "mods": list(crafts), "pools": list(grouped.items())},
    )

    # Build socketables.json (official PoE2 Runes & Soul Cores with slot-category effects)
    bit_by_row = [(r["Id"], r["Name"]) for r in bits]
    cat_by_row = [r["Id"] for r in tables["SoulCoreStatCategories"]]
    CAT_NORM = {
        "All": "all",
        "Martial Weapon": "weapon",
        "Caster Weapon": "caster",
        "Wand or Staff": "caster",
        "Sceptre": "caster",
        "Bow": "weapon",
        "Crossbow": "weapon",
        "Two Hand Mace": "weapon",
        "One Hand Mace": "weapon",
        "Armour": "armour",
        "Body Armour": "bodyarmour",
        "Helmet": "helmet",
        "Gloves": "gloves",
        "Boots": "boots",
        "Shield": "shield",
        "Buckler": "shield",
        "Buckler or Targe": "shield",
        "Shield or Buckler": "shield",
        "Non-parrying Shields": "shield",
        "Focus": "focus",
    }

    sc_stats_by_core = collections.defaultdict(list)
    for v in tables["SoulCoreStats"]:
        sc_stats_by_core[v.get("SoulCore")].append(v)

    socketables = []
    for row_id, v in enumerate(tables["SoulCores"]):
        bid, en_name = bit_by_row[v["BaseItemType"]]
        if not en_name or "Test" in en_name or "DNT" in en_name:
            continue
        cn_name = lp_cn.get("base_items", {}).get(bid) or en_name
        tw_name = lp_tw.get("base_items", {}).get(bid) or en_name
        effects = {}
        for sv in sc_stats_by_core.get(row_id, []):
            cat_raw = cat_by_row[sv["StatCategory"]]
            cat_key = CAT_NORM.get(cat_raw, "all")
            s_ids = [stat_id_by_row[x] for x in (sv.get("Stats") or [])]
            s_vals = sv.get("StatsValues") or []
            if not s_ids or not all(s_ids):
                continue
            en_line = format_csd(csd_en, s_ids, s_vals)
            if not en_line:
                continue
            cn_line = format_csd(csd_cn, s_ids, s_vals) or en_line
            tw_line = format_csd(csd_tw, s_ids, s_vals) or en_line
            bucket = effects.setdefault(cat_key, {"en": [], "cn": [], "tw": []})
            if en_line not in bucket["en"]:
                bucket["en"].append(en_line)
                bucket["cn"].append(cn_line)
                bucket["tw"].append(tw_line)
        if not effects:
            continue
        kind = "rune" if "Rune" in bid or "Rune" in en_name else "soulcore"
        socketables.append(
            {
                "id": bid,
                "name": en_name,
                "cn": cn_name,
                "tw": tw_name,
                "kind": kind,
                "reqLv": v.get("RequiredLevel") or 0,
                "effects": effects,
            }
        )

    socketables.sort(key=lambda x: (0 if x["kind"] == "rune" else 1, -x["reqLv"], x["name"]))
    write(data_dir / "socketables.json", {"items": socketables})
