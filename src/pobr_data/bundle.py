"""Produce a complete, portable runtime tree with deterministic ZIP metadata."""

import io
import json
import re
import subprocess
import tempfile
import zipfile
from pathlib import Path

from .crafting import build_crafting
from .locale import compile_locales, description_origins, supplement, write
from .sources import check, digest, document, locked, project, validate_locks

LOCALES = ("en", "zh-CN", "zh-TW")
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
        if read("ui-catalog.json")["meta"] != dict(meta, schema_version=1):
            raise ValueError("catalog does not match the game")
        # Schema 2 predates item help. A current release always needs it, and mixed
        # old/new locale sets are invalid even in a standalone schema check.
        help_locales = 0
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
            if lang != "en":
                display = read(f"display-{lang}.json")
                if not all(display.values()) or any(
                    "#" in t or re.search(r"\{[:}]", t) for t in display["templates"].values()
                ):
                    raise ValueError("missing or unresolved translations")
        if (current or help_locales) and help_locales != len(LOCALES):
            raise ValueError("missing item help in one or more locales")
        if not read("socketables.json")["items"] or not read("craft-mods.json")["pools"]:
            raise ValueError("missing crafting data")
        return meta


def build(root, dest):
    if dest.exists():
        raise ValueError("choose a new output directory")
    dest.parent.mkdir(exist_ok=True, parents=True)
    tag, filename = identity()
    with tempfile.TemporaryDirectory(dir=dest.parent) as temp:
        staging = Path(temp)
        projection, out = staging / "projection.json", staging / "runtime"
        tables, source = project(root)
        files = source["tables"]["Descriptions"]["files"]
        supplement(files, root)
        origins = description_origins(files)
        write(projection, source)
        del source, files
        subprocess.run(["target/release/pobr-pack", projection, out], check=True)
        locales = compile_locales(root, tables, out, origins)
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
