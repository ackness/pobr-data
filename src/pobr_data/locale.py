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
RGB_DOUBLE = re.compile(r"<rgb\([0-9, ]+\)>\{\{([^{}]*(?:\{[^{}]*\}[^{}]*)*)\}\}")
RGB_SINGLE = re.compile(r"<rgb\([0-9, ]+\)>\{([^{}]+)\}")
CN_MARKER = re.compile(r"^[■▪●◆★☆▲▼]+\s*")


def strip_markup(text):
    text = re.sub(r"\[(?:[^\]|]+\|)?([^\]]+)\]", r"\1", text)
    return text.strip()


def unstyle(text):
    # Preserve the innermost value and its format placeholders without greedy cross-span capture.
    prev = None
    while prev != text:
        prev = text
        text = RGB_DOUBLE.sub(r"\1", text)
        text = RGB_SINGLE.sub(r"\1", text)
    return text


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


def _clean_cn_branches(branches, existing_texts=None):
    plain_keys = {
        (tuple(b["quantifier_tokens_raw"]), strip_markup(b["template_raw"]))
        for b in branches
        if "<rgb(" not in b["template_raw"]
    }
    cleaned = []
    seen = set()
    for branch in branches:
        raw = branch["template_raw"]
        text = unstyle(raw)
        q_key = (tuple(branch["quantifier_tokens_raw"]), strip_markup(text))
        if existing_texts is not None and (CN_MARKER.match(text) or q_key in existing_texts):
            continue
        # Drop Tencent-only tier-color sub-ranges when an uncolored sibling covers the same text.
        if "<rgb(" in raw and q_key in plain_keys:
            continue
        dedup_key = (tuple(branch["condition_tokens_raw"]), *q_key)
        if dedup_key in seen:
            continue
        seen.add(dedup_key)
        cleaned.append({**branch, "template_raw": text})
    return cleaned


def supplement(files, root, *, merge_variants=False):
    """Fill absent Simplified Chinese groups and optionally append distinct Tencent CN item branches."""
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
            match = lookup.get(signature(record))
            if not match:
                continue
            existing = next((g for g in groups if g["declared_language"] == "Simplified Chinese"), None)
            if existing is None:
                branches = _clean_cn_branches(match["branches"])
                if branches:
                    groups.append({**match, "branches": branches})
            elif merge_variants:
                existing_texts = {
                    (tuple(b["quantifier_tokens_raw"]), strip_markup(unstyle(b["template_raw"])))
                    for b in existing["branches"]
                }
                # Keep international branches first so display templates and formatters stay unchanged.
                existing["branches"].extend(_clean_cn_branches(match["branches"], existing_texts))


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


def description_origins(files):
    """Track collect_csd_records' file and record order without adding fields to the runtime."""
    origins = defaultdict(list)
    for path in sorted(files):
        for i, record in enumerate(files[path]["records"]):
            for group in record["groups"]:
                origins[group["declared_language"]].append((path, i, record["ids"]))
    return origins


def display_rows(rows, origins):
    for row, (path, index, ids) in zip(rows, origins, strict=True):
        if row["ids"] != ids:
            raise ValueError("description record identity changed")
        yield dict(row, origin=(path, index))


def templates(en, localized, entries):
    def index(records):
        lines = defaultdict(list)
        for row in records:
            # One record can have multiple phrasings for the same roll. Extra localized
            # alternatives must not displace the first match or spill into another record.
            order = defaultdict(int)
            for branch in row["branches"]:
                # Display substitutions reuse the already formatted English rolls.
                key = (row.get("origin"), tuple(row["ids"]), tuple(branch["conditions"]))
                lines[key, order[key]].append(strip_markup(branch["template"]))
                order[key] += 1
        return lines

    source = index(en)
    translations = {}
    for key, texts in index(localized).items():
        originals = source.get(key, [])
        if len(originals) != len(texts):
            originals = list(dict.fromkeys(originals))
            texts = list(dict.fromkeys(texts))
        if len(originals) != len(texts):
            continue
        for original, text in zip(originals, texts, strict=True):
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


# The pack orders contextual descriptions first, then the native item descriptions.
def index_csd(lp):
    return {tuple(r["ids"]): r["branches"] for r in lp["csd"] if r["branches"]}


def template_for_ids(csd_map, stat_ids, vals):
    def matches(c, v):
        if not c or c == "#":
            return True
        if c.startswith("!"):
            return v != float(c[1:])
        if "|" not in c:
            return v == float(c)
        lo, hi = c.split("|", 1)
        return (lo == "#" or v >= float(lo)) and (hi == "#" or v <= float(hi))

    for br in csd_map.get(tuple(stat_ids), []):
        if all(matches(c, v) for c, v in zip(br["conditions"], vals)):
            positions = iter(range(len(stat_ids)))
            tpl = re.sub(
                r"\{(?=[:}])", lambda _, it=positions: "{" + str(next(it)), strip_markup(br["template"])
            )
            if tpl:
                return tpl, br.get("units", [])


def format_csd(csd_map, stat_ids, vals):
    match = template_for_ids(csd_map, stat_ids, vals)
    if not match:
        return None
    tpl, units = match

    def repl(m):
        i = int(m.group(1))
        if i >= len(vals):
            return m.group(0)
        scale, offset = units[i] if units else (1, 0)
        value = (vals[i] - offset) / scale
        sign = "+" if "+" in (m.group(2) or "") and value >= 0 else ""
        return sign + f"{value:.2f}".rstrip("0").rstrip(".")

    return re.sub(r"\{(\d+)(?::([^}]+))?\}", repl, tpl)


def keyword_popups(english, default, local=None):
    """Keep display text separate from the stat decoder, keyed by native link target."""
    entries = {}
    seen = set()
    for source, base, row in zip(english, default, english if local is None else local, strict=True):
        key = source["Id"]
        if not key or key.lower() in seen or source != base or key != row["Id"]:
            raise ValueError("invalid keyword identity or English text")
        seen.add(key.lower())
        if key == "Test" or not source["Term"] or not source["Definition"]:
            continue
        if any("[DNT" in r[k] for r in (source, row) for k in ("Term", "Definition")):
            continue
        term = strip_markup(row["Term"])
        text = strip_markup(row["Definition"]).replace("\r\n", "\n")
        # Expedition runes embed texture and font directives inside the definition.
        text = re.sub(r"<<[^>]+>>|<[^>]+>|[{}]", "", text).strip()
        if term and text and (local is None or HAN.search(text)):
            entries[key] = {"term": term, "definition": text}
    return entries


def affinity_bonuses(game, locale, labels):
    """Render the ordered, per-item grants using the same choices as the engine."""
    rules = game["affinities"]
    tags = {mask: tag for tag, mask in rules["tags"].items()}
    names = defaultdict(list)
    for row in labels:
        if len(row["ids"]) != 1 or (stat := row["ids"][0]) not in rules["choices"]:
            continue
        for branch in row["branches"]:
            key = branch["conditions"][0]
            if key in rules["choices"][stat]:
                names[stat, key].append(branch["template"])
    csd = index_csd(locale)
    result = []
    for stat, choices in rules["choices"].items():
        for key, choice in choices.items():
            lines = [format_csd(csd, [s], [v]) for s, v in choice["stats"]]
            if not names[stat, key] or not lines or any(not line or "{" in line for line in lines):
                raise ValueError(f"incomplete affinity text for {stat}/{key}")
            result.append({"labels": names[stat, key], "tag": tags[choice["tag"]], "bonuses": lines})
    return result


def ensure_recipe_entries(catalog, en_bases, loc_bases, entries, lang):
    """Ensure every passive anoint emotion name has a localized display entry."""
    needed = {emotion for passive in catalog.get("passives", ()) for emotion in passive.get("recipe", ())}
    missing = {e for e in needed if not isinstance(entries.get(e), str) or not entries[e].strip()}
    if not missing:
        return
    by_name = defaultdict(set)
    for base_id, en_name in en_bases.items():
        if (
            base_id.startswith("Metadata/Items/Currency/")
            and en_name in missing
            and isinstance(localized := loc_bases.get(base_id), str)
            and localized.strip()
        ):
            by_name[en_name].add(localized)
    for name in sorted(missing):
        values = by_name.get(name)
        if not values or len(values) != 1:
            raise ValueError(f"missing or ambiguous recipe emotion translation in {lang}: {name}")
        entries[name] = next(iter(values))


def unique_jewel_names(jewel_limits, reference, default, local=None):
    """Map canonical English Words.Text from UniqueJewelLimits to localized display names."""
    wanted = {}
    for row in jewel_limits:
        if (idx := row.get("JewelName")) is None:
            continue
        word = reference[idx]
        if word["Text"].strip():
            wanted[word["HASH32"]] = word["Text"]
    if not wanted:
        return {}
    if local is None:
        return {
            wanted[r["HASH32"]]: strip_markup(r["Text2"] or r["Text"])
            for r in reference
            if r["HASH32"] in wanted
        }
    ref_text = {r["HASH32"]: r["Text"] for r in reference}
    default_text = {r["HASH32"]: r["Text"] for r in default}
    result = {}
    for identity, _original, value in pair(reference, default, local, "HASH32", "Text2"):
        if (canonical := wanted.get(identity)) and default_text.get(identity) == ref_text.get(identity):
            result[canonical] = value
    return result


def compile_locales(root, tables, out, origins):
    locales = {
        lang: json.loads((out / f"locale-{lang}.json").read_bytes()) for lang in ("en", "zh-CN", "zh-TW")
    }
    en = locales["en"]
    keywords = tables["KeywordPopups"]
    en["keywords"] = keyword_popups(keywords, keywords)
    for table_id in ("BaseItemTypes", "ActiveSkills", "PassiveSkills", "Ascendancy"):
        field, section = LABELS[table_id]
        en[section] = {r["Id"]: r[field] for r in tables[table_id] if r["Id"] and r[field]}
    if en_jewels := unique_jewel_names(tables["UniqueJewelLimits"], tables["Words"], tables["Words"]):
        en["unique_jewel_names"] = en_jewels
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

        fields = ("Id", "Term", "Definition")
        default = keywords if realm == "international" else rows("KeywordPopups", fields)
        loc["keywords"] = keyword_popups(keywords, default, rows("KeywordPopups", fields, subdir + "/"))

        for name, (field, section) in LABELS.items():
            key = "HASH32" if name == "Words" else "Id"
            fields = ("HASH32", "Text", field) if name == "Words" else (key, field)
            local = rows(name, fields, subdir + "/")
            originals = tables[name] if realm == "international" else rows(name, fields)
            if name == "Words" and (
                jewels := unique_jewel_names(tables["UniqueJewelLimits"], tables["Words"], originals, local)
            ):
                loc["unique_jewel_names"] = jewels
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

        display["templates"] = templates(
            display_rows(en["csd"], origins[None]), display_rows(loc["csd"], origins[subdir]), entries
        )
        for name in list(entries):
            if "#" in name:
                text = entries.pop(name)
                if name.count("#") == text.count("#") == 1 and not re.search(r"\d", name):
                    display["templates"].setdefault(
                        name.replace("+#", "#").lower(), text.replace("+#", "{0:+d}").replace("#", "{0}")
                    )
        localize_selections(game, loc, entries, document("rc1-zh-TW") if lang == "zh-TW" else {})
        ensure_recipe_entries(catalog, en["base_items"], loc["base_items"], entries, lang)
        write(out / f"display-{lang}.json", display)
    for lang, locale in locales.items():
        locale["affinity_bonuses"] = affinity_bonuses(game, locale, (game if lang == "en" else locale)["csd"])
        write(out / f"locale-{lang}.json", locale)
    return locales


def write(path: Path, data):
    path.write_text(
        json.dumps(data, ensure_ascii=False, allow_nan=False, separators=(",", ":"), sort_keys=True),
        encoding="utf-8",
    )
