"""Client source locks contain only native names, offsets and digests."""

import hashlib
import json
import re
import struct
import tempfile
import urllib.request
from itertools import accumulate
from pathlib import Path, PurePosixPath

from . import native

ITEM_DESCRIPTIONS = frozenset(
    {
        "Data/StatDescriptions/passive_skill_aura_stat_descriptions.csd",
        "Data/StatDescriptions/passive_skill_stat_descriptions.csd",
        "Data/StatDescriptions/stat_descriptions.csd",
    }
)
# Ordered from most contextual to most general so later records win in display indexes.
SKILL_DESCRIPTIONS = (
    "Data/StatDescriptions/meta_gem_stat_descriptions.csd",
    "Data/StatDescriptions/gem_stat_descriptions.csd",
    "Data/StatDescriptions/active_skill_gem_stat_descriptions.csd",
    "Data/StatDescriptions/skill_stat_descriptions.csd",
)
SPECIFIC_SKILL_PREFIX = "Data/StatDescriptions/specific_skill_stat_descriptions/"
SPECIFIC_SKILL_STEM = re.compile(r"[a-z0-9_-]+(?:/[a-z0-9_-]+)*")


def document(name):
    return json.loads(Path("inputs", name + ".json").read_bytes())


def digest(data):
    return hashlib.sha256(data).hexdigest()


def check(data, pin):
    if len(data) != pin["bytes"] or digest(data) != pin["sha256"]:
        raise ValueError("input length or SHA-256 mismatch")
    return data


def locked(root, name, pin):
    path = root / name
    if not path.resolve().is_relative_to(root.resolve()) or path.is_symlink() or not path.is_file():
        raise ValueError(f"missing or unsafe input: {name}")
    if not 0 < pin["bytes"] <= 64 * 1024**2 or path.stat().st_size != pin["bytes"]:
        raise ValueError(f"invalid input size: {name}")
    return check(path.read_bytes(), pin)


def validate_locks():
    release = document("release")
    patch = release["game_patch"]
    if not re.fullmatch(r"\d+(?:\.\d+){4}", patch) or not re.fullmatch(
        "[0-9a-f]{40}", release["tree"]["commit"]
    ):
        raise ValueError("invalid client identity")
    layout = document("layout")
    base_csd = ITEM_DESCRIPTIONS | set(SKILL_DESCRIPTIONS)
    specific_csd = {}
    for realm in ("international", "china"):
        pins = document(realm)
        if realm == "international" and not all(f"Data/Balance/{name}.datc64" in pins for name in layout):
            raise ValueError("missing international table")
        csd_names = {name for name in pins if name.endswith(".csd")}
        if not base_csd <= csd_names:
            raise ValueError(f"missing {realm} CSD locks")
        extra_csd = csd_names - base_csd
        if not extra_csd or any(
            not name.startswith(SPECIFIC_SKILL_PREFIX)
            or not SPECIFIC_SKILL_STEM.fullmatch(
                name.removeprefix(SPECIFIC_SKILL_PREFIX).removesuffix(".csd")
            )
            for name in extra_csd
        ):
            raise ValueError(f"unexpected {realm} CSD lock set")
        if any(name.startswith(SPECIFIC_SKILL_PREFIX) and not name.endswith(".csd") for name in pins):
            raise ValueError(f"unexpected {realm} specific skill resource")
        specific_csd[realm] = extra_csd
        for name, pin in pins.items():
            for path in (name, pin.get("bundle", name)):
                if (
                    not re.fullmatch(r"[a-zA-Z0-9._ /-]+", path)
                    or ".." in path
                    or PurePosixPath(path).is_absolute()
                ):
                    raise ValueError("invalid resource path")
            if not re.fullmatch("[0-9a-f]{64}", pin["sha256"]) or not 0 < pin["bytes"] <= 64 * 1024**2:
                raise ValueError("invalid resource pin")
    if specific_csd["international"] != specific_csd["china"]:
        raise ValueError("mismatched specific skill CSD lock sets")
    return release


def project(root):
    """Keep translated strings outside the international numerical input."""
    release = validate_locks()
    layout = document("layout")
    tables, files, skill_files, specific_skill_files = {}, {}, {}, {}
    languages = (None, "Simplified Chinese", "Traditional Chinese")
    for name, pin in document("international").items():
        if "Traditional Chinese/" in name:
            continue
        data = locked(root / "international", name, pin)
        if name.endswith(".datc64"):
            key = Path(name).stem
            tables[key] = native.table(data, layout[key])
        elif name in ITEM_DESCRIPTIONS:
            files[name] = native.descriptions(data, languages)
        elif name in SKILL_DESCRIPTIONS:
            skill_files[name] = native.descriptions(data, languages)
        elif name.startswith(SPECIFIC_SKILL_PREFIX):
            specific_skill_files[name] = native.descriptions(data, languages)
        elif name == "Metadata/PassiveSkillGraph.psg":
            graph = data
    source = {
        k: {"rows": [{"_row": n, "values": v} for n, v in enumerate(rows)]}
        for k, rows in tables.items()
        if k not in {"Words", "KeywordPopups", "ClassPassiveSkillOverrides", "PassiveSkillTrees"}
    }
    source["Graph"] = native.passives(graph, tables)
    source["Descriptions"] = {"files": files}
    source["Tree"] = json.loads(locked(root, "tree.json", release["tree"]))
    return tables, {"game_patch": release["game_patch"], "tables": source}, skill_files, specific_skill_files


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def request(url, length, start=None):
    if not 0 < length <= 64 * 1024**2:
        raise ValueError("download outside bounds")
    headers = {"Accept-Encoding": "identity"}
    if start is not None:
        headers["Range"] = f"bytes={start}-{start + length - 1}"
    opener = urllib.request.build_opener(NoRedirect)
    with opener.open(urllib.request.Request(url, headers=headers), timeout=45) as response:
        if response.headers.get("cf-mitigated") or response.status != (206 if start is not None else 200):
            raise ValueError("unexpected client response")
        if start is not None and not response.headers.get("Content-Range", "").startswith(
            f"bytes {start}-{start + length - 1}/"
        ):
            raise ValueError("invalid CDN range")
        body = response.read(length + 1)
        if len(body) != length:
            raise ValueError("truncated or oversized download")
        return body


class Bundle:
    def __init__(self, url):
        self.url = url
        a, b, header, codec, flag, size, packed, count, block, *pad = struct.unpack(
            "<IIIIIQQIIIIII", request(url, 60, 0)
        )
        if (
            a != size
            or b != packed
            or header != 48 + 4 * count
            or codec not in (8, 9, 12)
            or flag != 1
            or any(pad)
            or not 0 < block <= 4 * 1024**2
            or not 0 < count <= 65536
            or count != (size + block - 1) // block
        ):
            raise ValueError("invalid bundle header")
        sizes = struct.unpack(f"<{count}I", request(url, 4 * count, 60))
        if sum(sizes) != packed or not min(sizes) or max(sizes) > 8 * 1024**2:
            raise ValueError("invalid bundle offsets")
        self.offsets = list(accumulate(sizes, initial=60 + 4 * count))
        self.size, self.block = size, block

    def read(self, start, length):
        import ooz

        if start < 0 or start + length > self.size or length <= 0:
            raise ValueError("resource outside bundle")
        result = bytearray()
        first, last = start // self.block, (start + length - 1) // self.block
        while first <= last:
            end = first + 1
            base = self.offsets[first]
            while end <= last and self.offsets[end + 1] - base <= 8 * 1024**2:
                end += 1
            packed = request(self.url, self.offsets[end] - base, base)
            for i in range(first, end):
                offset = self.block * i
                size = min(self.block, self.size - offset)
                raw = ooz.decompress(packed[self.offsets[i] - base : self.offsets[i + 1] - base], size)
                if len(raw) != size:
                    raise ValueError("wrong decoded chunk size")
                result.extend(raw[max(0, start - offset) : start + length - offset])
            first = end
        return bytes(result)


def fetch(root):
    """Fetch GGG's locked client ranges and official tree into a new directory."""
    release = validate_locks()
    if root.exists():
        raise ValueError("fetch destination must not exist")
    root.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=root.parent) as temp:
        dest = Path(temp)
        tree = release["tree"]
        url = (
            f"https://raw.githubusercontent.com/grindinggear/poe2-skilltree-export/{tree['commit']}/data.json"
        )
        (dest / "tree.json").write_bytes(check(request(url, tree["bytes"]), tree))
        bundles = {}
        for name, pin in document("international").items():
            url = f"https://patch-poe2.poecdn.com/{release['game_patch']}/Bundles2/{pin['bundle']}"
            if url not in bundles:
                bundles[url] = Bundle(url)
            data = bundles[url].read(pin["offset"], pin["bytes"])
            path = dest / "international" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(check(data, pin))
        dest.rename(root)
