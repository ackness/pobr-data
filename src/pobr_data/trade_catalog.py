"""Compile and validate the dual-realm Trade2 stat filter catalog."""

import json
import re
from pathlib import Path

from .locale import HAN, strip_markup, write
from .sources import document, locked

TRADE_GROUPS = (
    "explicit",
    "implicit",
    "enchant",
    "rune",
    "fractured",
    "desecrated",
    "crafted",
    "pseudo",
    "skill",
)
GROUP_INDEX = {group: bit for bit, group in enumerate(TRADE_GROUPS)}
PREFIXED_GROUPS = frozenset(TRADE_GROUPS[:7])
MAX_GROUP_MASK = (1 << len(TRADE_GROUPS)) - 1

SUFFIX_RE = re.compile(r"^(?:stat_\d{1,12}(?:\|\d{1,10})?|forgemarked\|\d{1,6})$")
PSEUDO_RE = re.compile(r"^pseudo\.pseudo_[a-z0-9_]{1,64}$")
SKILL_RE = re.compile(r"^skill\.[a-z0-9_]{1,64}$")
LOCAL_SUFFIX_EN = " (Local)"
LOCAL_SUFFIX_CN = " (区域)"
LOCAL_SUFFIX_TW = " (局部)"
PLACEHOLDER_RE = re.compile(r"\{0(?::[^}]+)?\}")


def canonical_trade_key(group: str, raw_id: str) -> str:
    """Validate a Trade2 filter ID and return its canonical deduplication key."""
    if group in PREFIXED_GROUPS:
        prefix = group + "."
        if not raw_id.startswith(prefix):
            raise ValueError(f"trade filter id {raw_id!r} does not match group {group!r}")
        suffix = raw_id[len(prefix) :]
        if not SUFFIX_RE.fullmatch(suffix):
            raise ValueError(f"unexpected trade stat suffix {suffix!r}")
        return suffix
    if group == "pseudo":
        if not PSEUDO_RE.fullmatch(raw_id):
            raise ValueError(f"unexpected pseudo trade id {raw_id!r}")
        return raw_id
    if group == "skill":
        if not SKILL_RE.fullmatch(raw_id):
            raise ValueError(f"unexpected skill trade id {raw_id!r}")
        return raw_id
    raise ValueError(f"unsupported trade group {group!r}")


def _valid_canonical_key(key: str, mask: int) -> bool:
    if not isinstance(key, str) or not key:
        return False
    pseudo_bit = 1 << GROUP_INDEX["pseudo"]
    skill_bit = 1 << GROUP_INDEX["skill"]
    if mask == pseudo_bit:
        return PSEUDO_RE.fullmatch(key) is not None
    if mask == skill_bit:
        return SKILL_RE.fullmatch(key) is not None
    if mask & (pseudo_bit | skill_bit):
        return False
    return SUFFIX_RE.fullmatch(key) is not None


def _lookup_tw(
    en_text: str, is_local: bool, entries: dict[str, str], templates: dict[str, str]
) -> str | None:
    """Look up a verified Traditional Chinese rendering from display-zh-TW without guessing."""
    base = en_text.removesuffix(LOCAL_SUFFIX_EN) if is_local else en_text
    direct = entries.get(base)
    if direct and HAN.search(direct) and direct.count("#") == base.count("#"):
        return f"{direct}{LOCAL_SUFFIX_TW}" if is_local and not direct.endswith(LOCAL_SUFFIX_TW) else direct
    if base.count("#") == 1:
        tpl_key = base.replace("+#", "#").lower()
        tpl = templates.get(tpl_key)
        if tpl and HAN.search(tpl) and len(PLACEHOLDER_RE.findall(tpl)) == 1:
            rendered = PLACEHOLDER_RE.sub(lambda m: "+#" if "+" in m[0] else "#", tpl)
            if rendered.count("#") == 1:
                return f"{rendered}{LOCAL_SUFFIX_TW}" if is_local else rendered
    return None


def compile_trade_catalog(
    intl_doc: dict,
    cn_doc: dict,
    game_meta: dict,
    trade_pins: dict,
    display_tw: dict | None = None,
) -> dict:
    """Build deterministic Schema-1 trade-catalog.json from locked Intl and CN Trade2 stats."""
    records: dict[str, dict] = {}

    def ingest(doc: dict, realm_field: str, mask_field: str) -> None:
        result = doc.get("result")
        if not isinstance(result, list) or not result:
            raise ValueError("invalid trade stats document")
        for group_obj in result:
            group = group_obj.get("id")
            if group not in GROUP_INDEX:
                continue
            bit = 1 << GROUP_INDEX[group]
            for entry in group_obj.get("entries", []):
                raw_id = entry.get("id")
                raw_text = entry.get("text")
                if not isinstance(raw_id, str) or not isinstance(raw_text, str):
                    raise TypeError("invalid trade stat entry")
                key = canonical_trade_key(group, raw_id)
                text = strip_markup(raw_text)
                if not text:
                    continue
                rec = records.get(key)
                if rec is None:
                    rec = {"en": None, "cn": None, "gi": 0, "gc": 0, "local": False, "aliases": set()}
                    records[key] = rec
                rec[mask_field] |= bit
                if LOCAL_SUFFIX_EN in text or LOCAL_SUFFIX_CN in text:
                    rec["local"] = True
                if rec[realm_field] is None:
                    rec[realm_field] = text
                elif rec[realm_field] != text:
                    rec["aliases"].add(text)

    ingest(intl_doc, "en", "gi")
    ingest(cn_doc, "cn", "gc")

    tw_entries = (display_tw or {}).get("entries", {})
    tw_templates = (display_tw or {}).get("templates", {})

    compiled = []
    for key in sorted(records):
        rec = records[key]
        gi, gc = rec["gi"], rec["gc"]
        g = gi | gc
        if g == 0:
            continue
        row: dict = {"k": key, "g": g}
        if rec["en"]:
            row["en"] = rec["en"]
        if rec["cn"]:
            row["cn"] = rec["cn"]
        if rec["en"] and display_tw:
            tw = _lookup_tw(rec["en"], rec["local"], tw_entries, tw_templates)
            if tw:
                row["tw"] = tw
        if gi != gc:
            row["gi"] = gi
            row["gc"] = gc
        if rec["local"]:
            row["l"] = 1
        aliases = sorted(a for a in rec["aliases"] if a != rec["en"] and a != rec["cn"])
        if aliases:
            row["a"] = aliases
        compiled.append(row)

    return {
        "meta": {
            "schema_version": 1,
            "game_patch": game_meta["game_patch"],
            "realm": game_meta["realm"],
            "facts_sha256": game_meta["facts_sha256"],
            "trade_intl_sha256": trade_pins["international"]["sha256"],
            "trade_cn_sha256": trade_pins["china"]["sha256"],
        },
        "groups": list(TRADE_GROUPS),
        "entries": compiled,
    }


def valid_trade_catalog(doc: dict, game_meta: dict, trade_pins: dict) -> bool:
    """Strictly validate a Schema-1 trade-catalog.json payload."""
    if not isinstance(doc, dict):
        return False
    expected_meta = {
        "schema_version": 1,
        "game_patch": game_meta["game_patch"],
        "realm": game_meta["realm"],
        "facts_sha256": game_meta["facts_sha256"],
        "trade_intl_sha256": trade_pins["international"]["sha256"],
        "trade_cn_sha256": trade_pins["china"]["sha256"],
    }
    if doc.get("meta") != expected_meta or doc.get("groups") != list(TRADE_GROUPS):
        return False
    entries = doc.get("entries")
    if not isinstance(entries, list) or not entries:
        return False
    prev_key = ""
    for row in entries:
        if not isinstance(row, dict):
            return False
        key = row.get("k")
        g = row.get("g")
        if (
            not isinstance(key, str)
            or key <= prev_key
            or not isinstance(g, int)
            or isinstance(g, bool)
            or not (1 <= g <= MAX_GROUP_MASK)
            or not _valid_canonical_key(key, g)
        ):
            return False
        prev_key = key
        en = row.get("en")
        cn = row.get("cn")
        tw = row.get("tw")
        if (en is not None and (not isinstance(en, str) or not en)) or (
            cn is not None and (not isinstance(cn, str) or not cn)
        ):
            return False
        if not en and not cn:
            return False
        if tw is not None and (not isinstance(tw, str) or not tw):
            return False
        if "gi" in row or "gc" in row:
            gi, gc = row.get("gi"), row.get("gc")
            if (
                not isinstance(gi, int)
                or isinstance(gi, bool)
                or not isinstance(gc, int)
                or isinstance(gc, bool)
                or not (0 <= gi <= MAX_GROUP_MASK)
                or not (0 <= gc <= MAX_GROUP_MASK)
                or gi == gc
                or (gi | gc) != g
            ):
                return False
        if "l" in row and row["l"] != 1:
            return False
        if "a" in row:
            aliases = row["a"]
            if (
                not isinstance(aliases, list)
                or not aliases
                or not all(isinstance(a, str) and a for a in aliases)
            ):
                return False
    return True


def build_trade_catalog(root: Path, out: Path) -> dict:
    """Read locked Intl/CN Trade2 stats and emit trade-catalog.json into out/."""
    pins = document("release")["trade"]
    intl_doc = json.loads(locked(root / "international", "stats.json", pins["international"]))
    cn_doc = json.loads(locked(root / "china", "stats.json", pins["china"]))
    game_meta = json.loads((out / "game-pack.json").read_bytes())["meta"]
    tw_path = out / "display-zh-TW.json"
    display_tw = json.loads(tw_path.read_bytes()) if tw_path.exists() else None
    catalog = compile_trade_catalog(intl_doc, cn_doc, game_meta, pins, display_tw)
    if not valid_trade_catalog(catalog, game_meta, pins):
        raise ValueError("generated invalid trade-catalog.json")
    write(out / "trade-catalog.json", catalog)
    return catalog
