"""Read the locked DAT columns, default passive graph and item descriptions."""

import re
import struct
from collections import defaultdict

# Foreign rows occupy 16 bytes, of which the first eight carry the row number.
SCALARS = {
    k: struct.Struct("<" + v)
    for k, v in {
        "bool": "?",
        "i32": "i",
        "u32": "I",
        "u16": "H",
        "f32": "f",
        "enumrow": "i",
        "row": "Q",
        "foreignrow": "Q8x",
        "string": "Q",
    }.items()
}
VECTOR = struct.Struct("<QQ")
NULL_ROW = 0xFEFEFEFEFEFEFEFE


def table(raw, layout, fields=None):
    """Project just the selected fields, retaining the native row order for joins."""
    (count,) = struct.unpack_from("<I", raw)
    width = layout["width"]
    start = 4 + width * count
    if width <= 0 or raw[start : start + 8] != b"\xbb" * 8:
        raise ValueError("unexpected DAT row width")

    def read_at(typ, column):
        scalar = SCALARS[typ]
        if typ == "string":

            def read(pos):
                offset = scalar.unpack_from(raw, pos)[0]
                # Some localized rows end in a single UTF-16 NUL.
                end = raw.find(bytes(2), start + offset)
                while end >= 0 and (end - start - offset) % 2:
                    end = raw.find(bytes(2), end + 1)
                if offset < 8 or end < 0:
                    raise ValueError("invalid DAT string")
                return raw[start + offset : end].decode("utf-16-le")
        elif typ in ("row", "foreignrow"):

            def read(pos):
                value = scalar.unpack_from(raw, pos)[0]
                return None if value == NULL_ROW else value
        else:

            def read(pos):
                return scalar.unpack_from(raw, pos)[0]

        if not column:
            return scalar.size, read

        def vector(pos):
            length, offset = VECTOR.unpack_from(raw, pos)
            if not length:
                return []
            first = start + offset
            end = first + length * scalar.size
            if offset < 8 or end > len(raw):
                raise ValueError("invalid DAT vector")
            return [read(i) for i in range(first, end, scalar.size)]

        return VECTOR.size, vector

    columns = []
    for key in fields or layout["fields"]:
        offset, kind = layout["fields"][key]
        size, read = read_at(kind.removesuffix("[]"), kind.endswith("[]"))
        if offset < 0 or offset + size > width:
            raise ValueError("DAT column outside row")
        columns.append((key, offset, read))
    return [{key: read(pos + off) for key, off, read in columns} for pos in range(4, start, width)]


def passives(raw, tables):
    """Read PSG v3 topology. Class changes replace definitions at the same graph position."""
    cursor = 0

    def take(fmt):
        nonlocal cursor
        result = struct.unpack_from("<" + fmt, raw, cursor)
        cursor += struct.calcsize("<" + fmt)
        return result

    trees = [r["PassiveSkillGraph"] for r in tables["PassiveSkillTrees"] if r["Id"] == "Default"]
    if take("BB") != (3, 0) or trees != ["Metadata/PassiveSkillGraph"]:
        raise ValueError("unsupported default graph")
    take(f"{take('B')[0]}x")
    roots = [take("II")[0] for _ in range(take("I")[0])]
    definitions, nodes = [], []
    ids = defaultdict(list)
    for index, row in enumerate(tables["PassiveSkills"]):
        stats = [
            {"stat": {"id": tables["Stats"][stat]["Id"]}, "value": row[f"Stat{i}Value"]}
            for i, stat in enumerate(row["Stats"], 1)
        ]
        ids[row["PassiveSkillGraphId"]].append(index)
        definitions.append({"definition": {"row": index}, "stats": stats})

    for _ in range(take("I")[0]):
        for _ in range(take("ffIIbI")[-1]):
            key, _, _, count = take("IIII")
            (index,) = ids[key]
            nodes.append(
                {
                    "graph_id": key,
                    "definition": {"row": index},
                    "connections": [take("Ii")[0] for _ in range(count)],
                }
            )
    found = {row["graph_id"] for row in nodes}
    if (
        cursor != len(raw)
        or len(found) != len(nodes)
        or len(set(roots)) != len(roots)
        or not set(roots) <= found
        or any(not set(n["connections"]) <= found for n in nodes)
    ):
        raise ValueError("invalid passive tree topology")

    def graph_id(row):
        return tables["PassiveSkills"][row]["PassiveSkillGraphId"]

    overrides = [
        {
            "character": {"row": row["CharacterToOverrideFor"]},
            "base_graph_id": graph_id(row["SkillToOverride"]),
            "replacement_graph_id": graph_id(row["Override"]),
        }
        for row in tables["ClassPassiveSkillOverrides"]
    ]
    return {"class_overrides": overrides, "default_graph_instances": nodes, "definitions": definitions}


BRANCH = re.compile(r'((?:[0-9\-|#!]+[ \t]+)+)(?:\w+[ \t]+)*"([^"\r\n]*)"((?:[ \t]+[\w%]+)*)')
LANG = re.compile(r'lang[ \t]+"([^"\r\n]+)"')


def descriptions(raw, languages):
    """Validate every branch before keeping the requested language groups."""
    if raw[:2] != b"\xff\xfe":
        raise ValueError("expected UTF-16LE CSD")
    lines = iter(s for line in raw[2:].decode("utf-16-le").split("\n") if (s := line.strip()))

    def take():
        line = next(lines, None)
        if line is None:
            raise ValueError("truncated CSD")
        return line

    records = []
    line = next(lines, None)
    while line is not None:
        directive = line.split()[0]
        if directive != "description":
            if directive not in ("no_identifiers", "no_description", "include") and not line.startswith('"'):
                raise ValueError("unsupported CSD directive")
            line = next(lines, None)
            continue
        count, *ids = take().split()
        if not ids or int(count) != len(ids):
            raise ValueError("invalid ordered stat IDs")
        groups, language = [], None
        while True:
            count = take()
            if not count.isdecimal():
                raise ValueError("invalid CSD group")
            branches = []
            for _ in range(int(count)):
                match = BRANCH.fullmatch(take())
                if match is None or len(conditions := match[1].split()) != len(ids):
                    raise ValueError("invalid CSD branch")
                if language in languages:
                    branches.append(
                        {
                            "condition_tokens_raw": conditions,
                            "template_raw": match[2],
                            "quantifier_tokens_raw": match[3].split(),
                        }
                    )
            if language in languages:
                groups.append({"declared_language": language, "branches": branches})
            line = next(lines, None)
            if line is None or not (match := LANG.fullmatch(line)):
                break
            language = match[1]
        records.append({"kind": "description", "ids": ids, "groups": groups})
    return {"records": records}
