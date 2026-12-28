"""Localized text joins. The international tables alone own IDs and numerical values."""

import json
import re
from collections import defaultdict
from pathlib import Path

from .native import descriptions, table
from .sources import document, locked

LABELS = {
    "BaseItemTypes": ("Name", "base_items"),
    "ActiveSkills": ("DisplayedName", "active_skills"),
    "PassiveSkills": ("Name", "passives"),
    "Ascendancy": ("Name", "ascendancies"),
    "Characters": ("Name", "ascendancies"),
    "GemEffects": ("SupportText", "support_texts"),
    "MonsterVarieties": ("Name", "monsters"),
    "ItemClasses": ("Name", "entries"),
    "Mods": ("Name", "rare_words"),
    "Words": ("Text2", "rare_words"),
}
FIELD = re.compile(r"[+-]?\{(\d*)(?::[^}]+)?\}")
HAN = re.compile(r"[\u3400-\u9fff]")


def strip_markup(text):
    text = re.sub(r"\[(?:[^\]|]+\|)?([^\]]+)\]", r"\1", text)
    return text.strip()


def unstyle(text):
    # Preserve the innermost value and its format placeholders.
    text = re.sub(r"<rgb\([0-9, ]+\)>\{\{(.*)\}\}", r"\1", text)
    return re.sub(r"<rgb\([0-9, ]+\)>\{([^{}]+)\}", r"\1", text)


def name_only(text):
    # Some local client captures carry a second line of price annotations.
    if match := re.fullmatch(r"<size:\d+>\{([^{}\n]+)\}(?:\n<(?:normal|rare|red)>.*)?", text):
        text = match[1]
    text = unstyle(text)
    text = re.sub(r"\s*‹[^›]*›$", "", text)
    return "" if re.search(r"[‹›]|<(?:size:|normal>)", text) else strip_markup(text)


def pair(reference, default, local, key, field):
    """Match native identities and same-patch English before accepting a translation."""
    if len(default) != len(local):
        raise ValueError("unpaired localized rows")
    english = {r[key]: r[field] for r in reference}
    for base, translated in zip(default, local, strict=True):
        identity, original = base[key], base[field]
        if identity != translated[key]:
            raise ValueError("localized row identity changed")
        if not original or not identity or english.get(identity) != original:
            continue
        name, value = strip_markup(original), name_only(translated[field])
        if (
            HAN.search(value)
            and sorted(FIELD.findall(name)) == sorted(FIELD.findall(value))
            and value.count("[") == value.count("]")
        ):
            yield identity, name, value


def trade(root):
    """The two official trade catalogs share stat IDs, including the native option suffix."""

    def rows(realm, pin):
        groups = json.loads(locked(root / realm, "stats.json", pin))["result"]
        return {r["id"]: r["text"] for g in groups for r in g["entries"]}

    pins = document("release")["trade"]
    english, china = (rows(k, pins[k]) for k in ("international", "china"))
    for key, name in english.items():
        localized = china.get(key, "")
        if HAN.search(localized) and name.count("#") == localized.count("#"):
            yield strip_markup(name), strip_markup(localized)


def signature(record):
    default = record["groups"][0]
    return (
        tuple(record["ids"]),
        tuple(
            (
                tuple(b["condition_tokens_raw"]),
                tuple(b["quantifier_tokens_raw"]),
                strip_markup(b["template_raw"]),
            )
            for b in default["branches"]
        ),
    )


def supplement(files, root):
    """Fill absent Simplified Chinese groups only for the same ordered IDs and English branches."""
    pins = document("china")
    for name, file in files.items():
        cn = descriptions(locked(root / "china", name, pins[name]), (None, "Simplified Chinese"))
        lookup = {}
        for record in cn["records"]:
            groups = record["groups"]
            if len(groups) == 2:
                key = signature(record)
                lookup[key] = groups[1] if key not in lookup else None
        for record in file["records"]:
            groups = record["groups"]
            if not any(g["declared_language"] == "Simplified Chinese" for g in groups):
                match = lookup.get(signature(record))
                if match:
                    for branch in match["branches"]:
                        branch["template_raw"] = unstyle(branch["template_raw"])
                    groups.append(match)


def template(original, text):
    """Map native field numbers to the order in which the user sees the rolls."""

    def fields(line):
        return [v or str(i) for i, v in enumerate(FIELD.findall(line))]

    source, target = fields(original), fields(text)
    if sorted(source) != sorted(target) or re.search(r"\d", FIELD.sub("", original)):
        return None
    positions = iter(source.index(key) for key in target)

    def replace(match):
        spec = match[0].partition(":")[2].removesuffix("}")
        if match[0].startswith("+") and "+" not in spec:
            spec = "+" + spec
        return "{" + str(next(positions)) + (":" + spec if spec else "") + "}"

    return FIELD.sub("#", original).lower(), FIELD.sub(replace, text)


def templates(en, localized, entries):
    def index(records):
        for row in records:
            for branch in row["branches"]:
                yield (tuple(row["ids"]), tuple(branch["conditions"])), strip_markup(branch["template"])

    source = dict(index(en))
    translations = {}
    for key, text in index(localized):
        original = source.get(key)
        if not original or not HAN.search(text):
            continue
        if not FIELD.search(original) and not FIELD.search(text):
            entries.setdefault(original, text)
        elif pair := template(original, text):
            translations.setdefault(*pair)
    return translations


def localize_selections(game, loc, entries, aliases):
    """Match saved labels to the same native branch without changing display text."""
    choices = game["affinities"]["choices"]
    selections = {
        r["ids"][0]: r["branches"] for r in loc["csd"] if len(r["ids"]) == 1 and r["ids"][0] in choices
    }
    owners = {}
    unmatched = set(aliases)
    for record in game["csd"]:
        if len(record["ids"]) != 1 or (stat := record["ids"][0]) not in choices:
            continue
        for branch in record["branches"]:
            if (key := branch["conditions"][0]) not in choices[stat]:
                continue
            name = branch["template"]
            unmatched.discard(name)
            for label in dict.fromkeys((entries[name], aliases.get(name, entries[name]))):
                if owners.setdefault(label, (stat, key)) != (stat, key):
                    raise ValueError("ambiguous affinity label")
                selections[stat].append(dict(branch, template=label))
    if unmatched:
        raise ValueError("unknown affinity alias source")


def compile_locales(root, tables, out):
    locales = {
        lang: json.loads((out / f"locale-{lang}.json").read_bytes()) for lang in ("en", "zh-CN", "zh-TW")
    }
    en = locales["en"]
    for table_id in ("BaseItemTypes", "ActiveSkills", "PassiveSkills", "Ascendancy"):
        field, section = LABELS[table_id]
        en[section] = {r["Id"]: r[field] for r in tables[table_id] if r["Id"] and r[field]}
    layout = document("layout")
    catalog = json.loads((out / "ui-catalog.json").read_bytes())
    game = json.loads((out / "game-pack.json").read_bytes())
    minions = {r["id"] for r in catalog["minions"]}
    for lang, realm, subdir in [
        ("zh-TW", "international", "Traditional Chinese"),
        ("zh-CN", "china", "Simplified Chinese"),
    ]:
        pins = document(realm)
        loc = locales[lang]
        display = {"entries": {}, "support_texts": {}, "monsters": {}, "rare_words": {}}
        entries = display["entries"]
        candidates = defaultdict(set)

        def rows(name, fields, prefix="", *, realm=realm, pins=pins):
            path = f"Data/Balance/{prefix}{name}.datc64"
            return table(locked(root / realm, path, pins[path]), layout[name], fields)

        for name, (field, section) in LABELS.items():
            key = "HASH32" if name == "Words" else "Id"
            fields = (key, field)
            local = rows(name, fields, subdir + "/")
            originals = tables[name] if realm == "international" else rows(name, fields)
            dest = display.get(section, loc.get(section))
            for identity, original, text in pair(tables[name], originals, local, key, field):
                if section == "rare_words":
                    dest.setdefault(original, text)
                elif section != "entries":
                    dest[identity] = text
                if section == "ascendancies":
                    dest[original] = text
                candidates[original].add(text)
        entries.update({key: next(iter(v)) for key, v in candidates.items() if len(v) == 1})
        if lang == "zh-CN":
            for original, text in trade(root):
                entries.setdefault(original, text)
        else:
            local = rows("Affinities", ("Id", "Key", "AffinityTier"), subdir + "/")
            for base, value in zip(tables["Affinities"], local, strict=True):
                if (base["Key"], base["AffinityTier"]) != (value["Key"], value["AffinityTier"]):
                    raise ValueError("invalid affinity identity")
                entries["Grants " + base["Id"]] = "獲得" + value["Id"]

        display["monsters"] = {k: v for k, v in display["monsters"].items() if k in minions}
        support = display.pop("support_texts")
        display["support_texts"] = {}
        for gem in tables["GemEffects"]:
            if (value := support.get(gem["Id"])) and gem["GrantedEffect"] is not None:
                effect = tables["GrantedEffects"][gem["GrantedEffect"]]["Id"]
                display["support_texts"].setdefault(effect, value)
        for skill in catalog["skills"]:
            if (aid := skill.get("active_id")) and (value := loc["base_items"].get(skill.get("base_id"))):
                loc["active_skills"].setdefault(aid, value)

        display["templates"] = templates(en["csd"], loc["csd"], entries)
        for name in list(entries):
            if "#" in name:
                text = entries.pop(name)
                if name.count("#") == text.count("#") == 1 and not re.search(r"\d", name):
                    display["templates"].setdefault(
                        name.replace("+#", "#").lower(), text.replace("+#", "{0:+d}").replace("#", "{0}")
                    )
        localize_selections(game, loc, entries, document("rc1-zh-TW") if lang == "zh-TW" else {})
        write(out / f"display-{lang}.json", display)
    for lang, locale in locales.items():
        write(out / f"locale-{lang}.json", locale)
    return locales


def write(path: Path, data):
    path.write_text(
        json.dumps(data, ensure_ascii=False, allow_nan=False, separators=(",", ":"), sort_keys=True),
        encoding="utf-8",
    )
