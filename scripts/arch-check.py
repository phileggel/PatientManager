#!/usr/bin/env python3
"""Enforce the project's own architecture rules, the ones a script can check.

    python3 scripts/arch-check.py                    # check, exit 1 on any violation
    python3 scripts/arch-check.py --write-allowlist  # shrink arch-allowlist.json to today's state

  A8  business logic lives in Rust; the frontend renders (TODO-016). A feature
      `.ts` file that is not a hook, a gateway, a store, a types file, a
      presenter or a style file is a logic file: no new one may appear.
      Sorting a list by a clicked column and filtering it by a search box are
      display state and stay in hooks (owner, 2026-10-05)

The other architecture rules are common ones: daneel's `arch-check.py` checks them
(docs/workflow.md).

Known blind spot: logic written inside a hook, a presenter or a types file, which no
file name reveals (each feature's audit covers it).

The allowlist is a ratchet: a file it does not record fails, and a recorded file that is
gone fails too until `--write-allowlist` drops it. Nothing is ever added by the script.
"""

import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOWLIST = ROOT / "arch-allowlist.json"
FRONTEND = ROOT / "src"
FEATURES = FRONTEND / "features"
# A8 — the kinds of feature `.ts` file that render, hold UI state or talk to the backend.
DISPLAY_FILE = re.compile(r"^(index|gateway|types)\.ts$|[sS]tore\.ts$|\.types\.ts$|\.styles\.ts$|[pP]resenter\.ts$")


def rel(path: Path) -> str:
    return path.relative_to(ROOT).as_posix()


def is_test(path: Path) -> bool:
    return ".test." in path.name or ".spec." in path.name or "__preview__" in path.parts


# --- rules -----------------------------------------------------------------


def is_logic_file(path: Path) -> bool:
    """True for a feature `.ts` file that is none of the display kinds (A8)."""
    if path.suffix != ".ts" or is_test(path) or "__fixtures__" in path.parts:
        return False
    if path.name.startswith("use"):
        return False  # a hook holds UI state, column sorting and search filtering included
    return not DISPLAY_FILE.search(path.name)


def a8_frontend_logic_files() -> list[str]:
    """The feature files that hold logic by their kind; the allowlist freezes the list."""
    return sorted(rel(path) for path in FEATURES.rglob("*.ts") if is_logic_file(path))


# --- allowlist ratchet -----------------------------------------------------


def ratchet_files(rule: str, actual: list[str], recorded: list[str]) -> list[str]:
    hits = [f"{rule} {file}: a new logic file in the frontend — logic lives in Rust" for file in sorted(set(actual) - set(recorded))]
    hits += [
        f"{rule} {file}: no longer a frontend logic file, allowlist still records it — run --write-allowlist"
        for file in sorted(set(recorded) - set(actual))
    ]
    return hits


def write_allowlist(files: list[str], recorded: list[str]) -> int:
    grew = sorted(set(files) - set(recorded))
    if grew:
        print("❌ refusing to write, these would grow — fix the code instead:")
        for item in grew:
            print(f"   {item}")
        return 1
    ALLOWLIST.write_text(json.dumps({"frontend_logic_files": files}, indent=2) + "\n", encoding="utf-8")
    print(f"✅ {ALLOWLIST.name} rewritten to today's state")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--write-allowlist",
        action="store_true",
        help="lower arch-allowlist.json to the current state (never raises it)",
    )
    args = parser.parse_args()

    recorded = json.loads(ALLOWLIST.read_text(encoding="utf-8"))["frontend_logic_files"]
    files = a8_frontend_logic_files()
    if args.write_allowlist:
        return write_allowlist(files, recorded)

    hits = ratchet_files("A8", files, recorded)
    if hits:
        print(f"❌ architecture check: {len(hits)} violation(s)")
        for hit in hits:
            print(f"   {hit}")
        return 1
    print(f"✅ architecture check: A8 holds (frozen debt: {len(recorded)} frontend logic files)")
    return 0


if __name__ == "__main__":
    import usage_log

    usage_log.start()
    sys.exit(main())
