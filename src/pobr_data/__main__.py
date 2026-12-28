"""Build and check PoBR runtime data from the repository root."""

import argparse
import json
from pathlib import Path
from urllib.error import URLError

from .bundle import build, identity, verify
from .sources import fetch


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("fetch", help="fetch the locked GGG client and tree").add_argument(
        "destination", type=Path
    )
    compile_cmd = commands.add_parser("build", help="compile an offline source directory")
    compile_cmd.add_argument("sources", type=Path)
    compile_cmd.add_argument("destination", type=Path)
    verify_cmd = commands.add_parser("verify", help="check the complete runtime ZIP")
    verify_cmd.add_argument("archive", type=Path)
    verify_cmd.add_argument("--current", action="store_true", help="require the current release fields")
    commands.add_parser("identity", help="show the tag and release asset name")
    args = parser.parse_args()
    try:
        match args.action:
            case "identity":
                print(*identity())
            case "fetch":
                fetch(args.destination)
            case "build":
                print(json.dumps(build(args.sources, args.destination), indent=2))
            case "verify":
                current = args.current or args.archive.name == identity()[1]
                print(json.dumps(verify(args.archive, current=current)))
    except URLError as error:
        parser.exit(1, f"client download stopped ({getattr(error, 'code', 'network error')})\n")
    except (ValueError, KeyError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
