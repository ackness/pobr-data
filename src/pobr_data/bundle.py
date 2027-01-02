"""Produce a complete, portable runtime tree with deterministic ZIP metadata."""

import io
import json
import math
import re
import subprocess
import tempfile
import zipfile
from pathlib import Path

from .crafting import build_crafting
from .locale import compile_locales, description_origins, supplement, write
from .sources import (
    SKILL_DESCRIPTIONS,
    SPECIFIC_SKILL_PREFIX,
    SPECIFIC_SKILL_STEM,
    check,
    digest,
    document,
    locked,
    project,
    validate_locks,
)
from .trade_catalog import build_trade_catalog, valid_trade_catalog

LOCALES = ("en", "zh-CN", "zh-TW")
LOCALE_GROUPS = {"en": None, "zh-CN": "Simplified Chinese", "zh-TW": "Traditional Chinese"}
FILES = {
    "game-pack.json",
    "ui-catalog.json",
    "craft-mods.json",
    "socketables.json",
    "display-zh-CN.json",
    "display-zh-TW.json",
    "art/manifest.json",
    *(f"locale-{lang}.json" for lang in LOCALES),
}
SHEET = re.compile(r"sheets/[a-zA-Z0-9._-]+\.webp")


def identity():
    pin = validate_locks()
    version = f"{pin['game_patch']}-{pin['revision']}"
    return f"data/{version}", f"pobr-runtime-{version}.zip"


def atlas(root, out):
    release = document("release")
    with zipfile.ZipFile(io.BytesIO(locked(root, "art.zip", release["atlas"]))) as z:
        if sum(i.file_size for i in z.infolist()) > 64 * 1024**2 or len(z.namelist()) != len(
            set(z.namelist())
        ):
            raise ValueError("invalid atlas archive")
        doc = json.loads(z.read("art-manifest.json"))
        if doc["official_tree_revision"] != release["tree"]["commit"] or doc["game"] != "poe2":
            raise ValueError("unexpected atlas source")
        (out / "sheets").mkdir(parents=True)
        for sheet in doc["sheets"].values():
            name = sheet["file"]
            if not SHEET.fullmatch(name):
                raise ValueError("invalid sheet name")
            (out / name).write_bytes(check(z.read(name), sheet))
            sheet["url"] = "/data/art/" + name
        write(out / "manifest.json", doc)


def _valid_skill_csd_branch(branch, count):
    if not isinstance(branch, dict):
        return False
    conditions = branch.get("conditions")
    if (
        not isinstance(conditions, list)
        or len(conditions) != count
        or not all(isinstance(c, str) for c in conditions)
        or not isinstance(branch.get("template"), str)
    ):
        return False
    if "units" not in branch:
        return True
    units = branch["units"]
    return (
        isinstance(units, list)
        and len(units) == count
        and all(
            isinstance(pair, list)
            and len(pair) == 2
            and all(
                isinstance(n, (int, float)) and not isinstance(n, bool) and math.isfinite(n) for n in pair
            )
            and pair[0] != 0
            for pair in units
        )
    )


def _valid_skill_csd(records, expected_lang):
    if not isinstance(records, list) or not records:
        return False
    for record in records:
        if not isinstance(record, dict):
            return False
        ids = record.get("ids")
        branches = record.get("branches")
        if (
            not isinstance(ids, list)
            or not ids
            or not all(isinstance(s, str) and s for s in ids)
            or record.get("lang") != expected_lang
            or not isinstance(branches, list)
            or not branches
            or not all(_valid_skill_csd_branch(b, len(ids)) for b in branches)
            or not any(b["template"].strip() for b in branches)
        ):
            return False
    return True


def _valid_quality_pairs(pairs):
    return isinstance(pairs, list) and all(
        isinstance(pair, list)
        and len(pair) == 2
        and isinstance(pair[0], str)
        and bool(pair[0])
        and isinstance(pair[1], int)
        and not isinstance(pair[1], bool)
        and -(2**31) <= pair[1] < 2**31
        for pair in pairs
    )


def _valid_bound_inputs(game, *, required):
    monsters = game.get("monster_varieties", [])
    parents = game.get("base_skill_effects")
    if not isinstance(monsters, list) or not all(isinstance(m, dict) for m in monsters):
        return False
    if "base_skill_effects" not in game and not any("experience_mult" in m for m in monsters):
        return not required
    if not isinstance(parents, dict) or not parents or not monsters:
        return False
    for monster in monsters:
        value = monster.get("experience_mult")
        if type(value) is not int or not 0 < value < 2**31:
            return False
    active = {
        row["effect_id"]
        for row in game.get("skill_sets", [])
        if row.get("is_primary") is True
        and row.get("is_support", False) is False
        and isinstance(row.get("effect_id"), str)
        and row["effect_id"].strip()
    }
    return all(
        child in active and isinstance(base, str) and base in active and base not in parents
        for child, base in parents.items()
    )


def _valid_mod_affinity_tags(mods, *, required):
    if not isinstance(mods, list):
        return False
    seen = 0
    nonzero = False
    for mod in mods:
        if not isinstance(mod, dict):
            return False
        if "affinity_tags" not in mod:
            continue
        tags = mod["affinity_tags"]
        if not isinstance(tags, int) or isinstance(tags, bool) or tags < 0 or tags > 0xFFFF_FFFF:
            return False
        seen += 1
        nonzero |= tags != 0
    if seen and seen != len(mods):
        return False
    return not (required and (not mods or seen != len(mods) or not nonzero))


def _valid_alternate_quality_stats(skill_sets, *, required):
    if not isinstance(skill_sets, list):
        return False
    populated = 0
    for skill_set in skill_sets:
        if not isinstance(skill_set, dict):
            return False
        if "alternate_quality_stats" not in skill_set:
            continue
        alt = skill_set["alternate_quality_stats"]
        if not _valid_quality_pairs(alt):
            return False
        if alt:
            populated += 1
    return not required or populated > 0


def _valid_specific_skill_csd(mapping, expected_lang):
    if not isinstance(mapping, dict) or not mapping:
        return False
    return all(
        isinstance(stem, str)
        and SPECIFIC_SKILL_STEM.fullmatch(stem) is not None
        and _valid_skill_csd(records, expected_lang)
        for stem, records in mapping.items()
    )


def _valid_passive_recipes(passives, *, required):
    if not isinstance(passives, list):
        return False
    populated = 0
    for passive in passives:
        if not isinstance(passive, dict):
            return False
        if "recipe" not in passive:
            continue
        recipe = passive["recipe"]
        if (
            not isinstance(recipe, list)
            or len(recipe) != 3
            or not all(
                isinstance(emotion, str) and bool(emotion) and emotion == emotion.strip()
                for emotion in recipe
            )
        ):
            return False
        populated += 1
    return not required or populated > 0


def _valid_support_families(skill_sets, *, required):
    if not isinstance(skill_sets, list):
        return False
    populated = 0
    for skill_set in skill_sets:
        if not isinstance(skill_set, dict):
            return False
        if "gem_families" not in skill_set:
            continue
        fams = skill_set["gem_families"]
        if not isinstance(fams, list) or not all(isinstance(f, str) and bool(f.strip()) for f in fams):
            return False
        if fams:
            populated += 1
    return not required or populated > 0


def _valid_unlock_constraints(passives, *, required):
    if not isinstance(passives, list):
        return False
    populated = 0
    for passive in passives:
        if not isinstance(passive, dict):
            return False
        if "unlock_constraint" not in passive:
            continue
        uc = passive["unlock_constraint"]
        if not isinstance(uc, dict):
            return False
        asc = uc.get("ascendancy")
        nodes = uc.get("nodes", [])
        if asc is not None and (not isinstance(asc, str) or not asc.strip()):
            return False
        if not isinstance(nodes, list) or not all(
            isinstance(n, int) and not isinstance(n, bool) and n >= 0 for n in nodes
        ):
            return False
        if asc is None and not nodes:
            return False
        populated += 1
    return not required or populated > 0


def _valid_base_metadata(bases, *, required):
    if not isinstance(bases, list):
        return False
    saw_hidden = False
    saw_sockets = False
    for base in bases:
        if not isinstance(base, dict):
            return False
        if "hidden" in base:
            if not isinstance(base["hidden"], bool):
                return False
            saw_hidden |= base["hidden"]
        if "max_sockets" in base:
            cap = base["max_sockets"]
            if not isinstance(cap, int) or isinstance(cap, bool) or not 0 <= cap <= 2:
                return False
            saw_sockets |= cap > 0
        if "granted_skills" in base:
            grants = base["granted_skills"]
            if not isinstance(grants, list) or not all(isinstance(g, str) and bool(g) for g in grants):
                return False
    return not required or (saw_hidden and saw_sockets)


def _valid_item_granted_skills(mapping, *, required):
    if mapping is None:
        return not required
    if not isinstance(mapping, dict):
        return False
    for eff_id, entry in mapping.items():
        if not isinstance(eff_id, str) or not eff_id or not isinstance(entry, dict):
            return False
        bases = entry.get("base_items")
        if not isinstance(bases, list) or not bases or not all(isinstance(b, str) and bool(b) for b in bases):
            return False
        if "no_reservation" in entry and not isinstance(entry["no_reservation"], bool):
            return False
    return not required or bool(mapping)


def _valid_item_classes(mapping, *, required):
    if mapping is None:
        return not required
    if not isinstance(mapping, dict):
        return False
    for key, entry in mapping.items():
        if not isinstance(key, str) or not key.isdigit() or not isinstance(entry, dict):
            return False
        if not isinstance(entry.get("id"), str) or not entry["id"] or not isinstance(entry.get("name"), str):
            return False
        if "two_handed" in entry and not isinstance(entry["two_handed"], bool):
            return False
        if "max_sockets" in entry:
            cap = entry["max_sockets"]
            if not isinstance(cap, int) or isinstance(cap, bool) or not 0 <= cap <= 2:
                return False
    return not required or bool(mapping)


def _valid_extra_constants(mapping, *, required):
    if mapping is None:
        return not required
    if not isinstance(mapping, dict):
        return False
    for key, val in mapping.items():
        if (
            not isinstance(key, str)
            or not key
            or not isinstance(val, (int, float))
            or isinstance(val, bool)
            or not math.isfinite(val)
        ):
            return False
    return not required or bool(mapping)


def _valid_jewel_limits(mapping, *, required):
    if mapping is None:
        return not required
    if not isinstance(mapping, dict):
        return False
    saw_historic = False
    for key, entry in mapping.items():
        if not isinstance(key, str) or not key or not isinstance(entry, dict):
            return False
        limit = entry.get("limit")
        if not isinstance(limit, int) or isinstance(limit, bool) or not 1 <= limit <= 255:
            return False
        if "group" in entry:
            group = entry["group"]
            if not isinstance(group, str) or not group.strip():
                return False
            saw_historic |= group == "Historic"
    return not required or (bool(mapping) and saw_historic)


def _valid_unique_mod_affinities(affinities, valid_stats, *, required):
    if not isinstance(affinities, dict):
        return False
    if "unique_mods" not in affinities:
        return not required
    entries = affinities["unique_mods"]
    if not isinstance(entries, list):
        return False
    tags_map = affinities.get("tags")
    valid_mask = 0
    if isinstance(tags_map, dict):
        for mask in tags_map.values():
            if isinstance(mask, int) and not isinstance(mask, bool) and mask >= 0:
                valid_mask |= mask
    for entry in entries:
        if not isinstance(entry, dict):
            return False
        stats = entry.get("stats")
        tags = entry.get("tags")
        if (
            not isinstance(stats, list)
            or not stats
            or not isinstance(tags, int)
            or isinstance(tags, bool)
            or tags < 0
            or tags > 0xFFFF_FFFF
            or (tags & ~valid_mask) != 0
        ):
            return False
        for item in stats:
            if (
                not isinstance(item, list)
                or len(item) != 3
                or not isinstance(item[0], str)
                or not item[0].strip()
                or item[0] != item[0].strip()
                or item[0] not in valid_stats
                or not isinstance(item[1], int)
                or isinstance(item[1], bool)
                or not isinstance(item[2], int)
                or isinstance(item[2], bool)
                or not -(2**31) <= item[1] <= item[2] < 2**31
            ):
                return False
    return not required or bool(entries)


REQUIRED_PLAYER_BUFF_TEMPLATES = (
    "ArchonElemental",
    "ArchonFire",
    "ArchonCold",
    "ArchonLightning",
    "ArchonNature",
    "ArchonUndeath",
    "ArchonOfChayula",
    "DeadeyeTailwind",
    "PetrifiedBlood",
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
    "AscendancyGemlingChargeGenerator",
    "ReapersTouchKillstreak",
)


def _valid_buff_templates(buff_templates, valid_stats, *, required):
    if buff_templates is None:
        return not required
    if not isinstance(buff_templates, dict):
        return False
    for name, entry in buff_templates.items():
        if (
            not isinstance(name, str)
            or not name.strip()
            or name != name.strip()
            or not isinstance(entry, dict)
        ):
            return False
        duration = entry.get("duration")
        stats = entry.get("stats")
        if (
            not isinstance(duration, (int, float))
            or isinstance(duration, bool)
            or not math.isfinite(duration)
            or duration < 0
            or not isinstance(stats, dict)
            or not stats
        ):
            return False
        for stat_id, val in stats.items():
            if (
                not isinstance(stat_id, str)
                or not stat_id.strip()
                or stat_id != stat_id.strip()
                or stat_id not in valid_stats
                or not isinstance(val, int)
                or isinstance(val, bool)
                or val == 0
                or not -(2**31) <= val < 2**31
            ):
                return False
    if not required:
        return True
    has_wildwood = any(k.startswith("WildwoodEmpowerment") for k in buff_templates)
    return has_wildwood and all(k in buff_templates for k in REQUIRED_PLAYER_BUFF_TEMPLATES)


def _valid_flask_buff_stats(base_items, valid_stats, *, required):
    if not isinstance(base_items, list):
        return False
    saw_charm = False
    for base in base_items:
        if not isinstance(base, dict):
            return False
        flask = base.get("flask")
        has_stats = "flask_buff_stats" in base
        if has_stats:
            if not isinstance(flask, dict):
                return False
            entries = base["flask_buff_stats"]
            if not isinstance(entries, list) or not entries:
                return False
            seen = set()
            for item in entries:
                if (
                    not isinstance(item, list)
                    or len(item) != 2
                    or not isinstance(item[0], str)
                    or not item[0].strip()
                    or item[0] != item[0].strip()
                    or item[0] not in valid_stats
                    or item[0] in seen
                    or not isinstance(item[1], int)
                    or isinstance(item[1], bool)
                    or item[1] == 0
                    or not -(2**31) <= item[1] < 2**31
                ):
                    return False
                seen.add(item[0])
        if isinstance(flask, dict) and flask.get("life") == 0 and flask.get("mana") == 0:
            saw_charm = True
            if required and not has_stats:
                return False
    return not required or saw_charm


def _valid_tactician_buffs(skill_sets, buff_templates, *, required):
    if not isinstance(skill_sets, list):
        return False
    templates = buff_templates if isinstance(buff_templates, dict) else {}
    saw = False
    for entry in skill_sets:
        if not isinstance(entry, dict) or "tactician_buff" not in entry:
            continue
        buff_id = entry["tactician_buff"]
        if (
            entry.get("is_primary") is not True
            or entry.get("is_support") is True
            or not isinstance(buff_id, str)
            or not buff_id.strip()
            or buff_id != buff_id.strip()
            or buff_id not in templates
        ):
            return False
        saw = True
    return not required or saw


def _valid_unique_jewel_names(mapping, expected_keys, *, exact):
    if not isinstance(mapping, dict) or not mapping:
        return False
    for key, val in mapping.items():
        if (
            not isinstance(key, str)
            or not key.strip()
            or not isinstance(val, str)
            or not val.strip()
            or val != val.strip()
        ):
            return False
    if expected_keys:
        if exact:
            return set(mapping) == expected_keys
        return set(mapping) <= expected_keys
    return True


def verify(archive, *, current=False):
    release = validate_locks()
    with zipfile.ZipFile(archive) as z:
        names = set(z.namelist())
        if (
            len(names) != len(z.infolist())
            or not FILES <= names
            or any(
                i.external_attr >> 28 not in (0, 8) or not 0 < i.file_size <= 64 * 1024**2
                for i in z.infolist()
            )
            or sum(i.file_size for i in z.infolist()) > 160 * 1024**2
        ):
            raise ValueError("invalid runtime directory")

        def read(name):
            return json.loads(z.read(name))

        art = read("art/manifest.json")
        if (
            art["game_patch"] != release["game_patch"]
            or art["realm"] != "international"
            or art["official_tree_revision"] != release["tree"]["commit"]
            or not art["sheets"]
        ):
            raise ValueError("wrong atlas identity")
        expected = FILES.copy()
        if "trade-catalog.json" in names:
            expected.add("trade-catalog.json")
        for sheet in art["sheets"].values():
            path = sheet["file"]
            if not SHEET.fullmatch(path) or sheet["url"] != "/data/art/" + path:
                raise ValueError("invalid atlas route")
            expected.add("art/" + path)
            check(z.read("art/" + path), sheet)
        if names != expected:
            raise ValueError("unexpected runtime payload")
        game = read("game-pack.json")
        meta = game["meta"]
        if (
            meta["game_patch"] != release["game_patch"]
            or meta["realm"] != "international"
            or meta["schema_version"] != 18
            or not re.fullmatch("[a-f0-9]{64}", meta["facts_sha256"])
        ):
            raise ValueError("wrong pack identity")
        if not _valid_mod_affinity_tags(game.get("mods", []), required=current):
            raise ValueError("invalid or missing mod affinity_tags")
        if not _valid_alternate_quality_stats(game.get("skill_sets", []), required=current):
            raise ValueError("invalid or missing alternate_quality_stats")
        if not _valid_support_families(game.get("skill_sets", []), required=current):
            raise ValueError("invalid or missing support gem_families")
        if not _valid_unlock_constraints(game.get("passives", []), required=current):
            raise ValueError("invalid or missing passive unlock_constraint")
        if not _valid_base_metadata(game.get("base_items", []), required=current):
            raise ValueError("invalid or missing base item metadata")
        if not _valid_item_classes(game.get("item_classes"), required=current):
            raise ValueError("invalid or missing item_classes")
        if not _valid_extra_constants(game.get("extra_constants"), required=current):
            raise ValueError("invalid or missing extra_constants")
        if not _valid_item_granted_skills(game.get("item_granted_skills"), required=current):
            raise ValueError("invalid or missing item_granted_skills")
        if not _valid_jewel_limits(game.get("jewel_limits"), required=current):
            raise ValueError("invalid or missing jewel_limits")
        valid_stats = {
            s["id"]
            for s in game.get("stats", [])
            if isinstance(s, dict) and isinstance(s.get("id"), str) and s["id"]
        }
        if not _valid_unique_mod_affinities(game.get("affinities"), valid_stats, required=current):
            raise ValueError("invalid or missing unique_mods affinity metadata")
        if not _valid_buff_templates(game.get("buff_templates"), valid_stats, required=current):
            raise ValueError("invalid or missing buff_templates")
        if not _valid_flask_buff_stats(game.get("base_items", []), valid_stats, required=current):
            raise ValueError("invalid or missing charm flask_buff_stats")
        if not _valid_tactician_buffs(
            game.get("skill_sets", []), game.get("buff_templates"), required=current
        ):
            raise ValueError("invalid or missing tactician_buff")
        if not _valid_bound_inputs(game, required=current):
            raise ValueError("invalid or missing monster experience or base skill effects")
        jewel_name_keys = {
            k
            for k, v in (game.get("jewel_limits") or {}).items()
            if isinstance(v, dict) and not v.get("group")
        }
        catalog = read("ui-catalog.json")
        if catalog["meta"] != dict(meta, schema_version=1):
            raise ValueError("catalog does not match the game")
        if not _valid_passive_recipes(catalog.get("passives", []), required=current):
            raise ValueError("invalid or missing passive recipes")
        if not _valid_unlock_constraints(catalog.get("passives", []), required=current):
            raise ValueError("invalid or missing catalog unlock_constraint")
        if not _valid_base_metadata(catalog.get("bases", []), required=current):
            raise ValueError("invalid or missing catalog base metadata")
        recipe_emotions = {
            emotion
            for passive in catalog.get("passives", [])
            if isinstance(passive, dict) and isinstance(passive.get("recipe"), list)
            for emotion in passive["recipe"]
            if isinstance(emotion, str)
        }
        # Schema 2 predates item help, skill descriptions and specific skill descriptions.
        # A current release always needs all three, and partial locale sets are invalid even
        # in a standalone schema check.
        help_locales = 0
        skill_csd_locales = 0
        specific_skill_csd_locales = 0
        unique_jewel_name_locales = 0
        for lang in LOCALES:
            loc = read(f"locale-{lang}.json")
            if (
                loc["meta"] != dict(meta, schema_version=2, lang=lang)
                or not loc["base_items"]
                or not loc["csd"]
            ):
                raise ValueError("locale does not match the game")
            if "keywords" in loc or "affinity_bonuses" in loc:
                choices = game["affinities"]["choices"]
                bonuses = loc.get("affinity_bonuses")
                if not loc.get("keywords") or not bonuses or len(bonuses) != sum(map(len, choices.values())):
                    raise ValueError(f"incomplete item help in locale {lang}")
                help_locales += 1
            if "skill_csd" in loc:
                if not _valid_skill_csd(loc["skill_csd"], LOCALE_GROUPS[lang]):
                    raise ValueError(f"invalid skill descriptions in locale {lang}")
                skill_csd_locales += 1
            if "specific_skill_csd" in loc:
                if not _valid_specific_skill_csd(loc["specific_skill_csd"], LOCALE_GROUPS[lang]):
                    raise ValueError(f"invalid specific skill descriptions in locale {lang}")
                specific_skill_csd_locales += 1
            if "unique_jewel_names" in loc:
                if not _valid_unique_jewel_names(
                    loc["unique_jewel_names"], jewel_name_keys, exact=lang == "en"
                ):
                    raise ValueError(f"invalid unique jewel names in locale {lang}")
                unique_jewel_name_locales += 1
            if lang != "en":
                display = read(f"display-{lang}.json")
                if not all(display.values()) or any(
                    "#" in t or re.search(r"\{[:}]", t) for t in display["templates"].values()
                ):
                    raise ValueError("missing or unresolved translations")
                if recipe_emotions:
                    display_entries = display.get("entries")
                    if not isinstance(display_entries, dict) or not all(
                        isinstance(display_entries.get(e), str) and display_entries[e].strip()
                        for e in recipe_emotions
                    ):
                        raise ValueError(f"missing passive recipe translations in display-{lang}.json")
        if (current or help_locales) and help_locales != len(LOCALES):
            raise ValueError("missing item help in one or more locales")
        if (current or skill_csd_locales) and skill_csd_locales != len(LOCALES):
            raise ValueError("missing skill descriptions in one or more locales")
        if (current or specific_skill_csd_locales) and specific_skill_csd_locales != len(LOCALES):
            raise ValueError("missing specific skill descriptions in one or more locales")
        if (current or unique_jewel_name_locales) and unique_jewel_name_locales != len(LOCALES):
            raise ValueError("missing unique jewel names in one or more locales")
        if not read("socketables.json")["items"] or not read("craft-mods.json")["pools"]:
            raise ValueError("missing crafting data")
        if "trade-catalog.json" in names:
            if not valid_trade_catalog(read("trade-catalog.json"), meta, release["trade"]):
                raise ValueError("invalid trade catalog")
        elif current:
            raise ValueError("missing trade catalog")
        return meta


def build(root, dest):
    if dest.exists():
        raise ValueError("choose a new output directory")
    dest.parent.mkdir(exist_ok=True, parents=True)
    tag, filename = identity()
    with tempfile.TemporaryDirectory(dir=dest.parent) as temp:
        staging = Path(temp)
        projection = staging / "projection.json"
        skill_projection = staging / "skill-descriptions.json"
        out = staging / "runtime"
        tables, source, skill_files, specific_skill_files = project(root)
        files = source["tables"]["Descriptions"]["files"]
        supplement(files, root, merge_variants=True)
        supplement(skill_files, root)
        supplement(specific_skill_files, root)
        origins = description_origins(files)
        write(projection, source)
        write(
            skill_projection,
            {
                "files": [skill_files[name] for name in SKILL_DESCRIPTIONS],
                "specific_files": {
                    name.removeprefix(SPECIFIC_SKILL_PREFIX).removesuffix(".csd"): doc
                    for name, doc in sorted(specific_skill_files.items())
                },
            },
        )
        del source, files, skill_files, specific_skill_files
        subprocess.run(["target/release/pobr-pack", projection, out, skill_projection], check=True)
        locales = compile_locales(root, tables, out, origins)
        build_trade_catalog(root, out)
        build_crafting(tables, out, locales)
        atlas(root, out / "art")
        assets = staging / "assets"
        assets.mkdir()
        archive = assets / filename
        with zipfile.ZipFile(archive, "x") as z:
            for path in sorted(out.rglob("*")):
                if path.is_file():
                    info = zipfile.ZipInfo(path.relative_to(out).as_posix())
                    info.create_system = 3
                    info.external_attr = 0o100644 << 16
                    method = zipfile.ZIP_STORED if path.suffix == ".webp" else zipfile.ZIP_DEFLATED
                    z.writestr(info, path.read_bytes(), compress_type=method, compresslevel=9)
        meta = verify(archive, current=True)
        sha = digest(archive.read_bytes())
        (assets / "SHA256SUMS").write_text(f"{sha}  {filename}\n", encoding="ascii")
        assets.rename(dest)
        return {
            "tag": tag,
            "sha256": sha,
            "bytes": (dest / filename).stat().st_size,
            "facts_sha256": meta["facts_sha256"],
        }
