#!/usr/bin/env python3
"""Enforce the project's own architecture rules, the ones a script can check.

    python3 scripts/arch-check.py                    # check, exit 1 on any violation
    python3 scripts/arch-check.py --write-allowlist  # shrink arch-allowlist.json to today's state

  A8  business logic lives in Rust; the frontend renders (TODO-016). A feature
      `.ts` file that is not a hook, a gateway, a store, a types file, a
      presenter or a style file is a logic file: no new one may appear.
      Sorting a list by a clicked column and filtering it by a search box are
      display state and stay in hooks (owner, 2026-10-05).
      Whatever its kind, a feature file adds up no figure by `reduce` or in a loop
      (`.ts`, `.tsx`), and a `.ts` file holds no list of backend statuses (#1152): both
      come from the backend

The other architecture rules are common ones: daneel's `arch-check.py` checks them
(docs/workflow.md).

Known blind spots, which each feature's audit covers: any other logic inside a hook, a
presenter or a types file; two fields added (`a.x + b.x`), a `reduce` given a named
function; statuses compared one by one (`||`, a `switch`), which a presenter also does to
choose a word or a colour, or paired with something else in a list; a list of statuses in
a component; which sum it is, in the files of TYPED_TOTALS.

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

BINDINGS = FRONTEND / "bindings.ts"
# A8 — the one sum each of these files may hold, and why (docs/frontend-rules.md F5).
TYPED_TOTALS = {
    "src/features/fund-payment-match/reconciliation_results/cards/GroupMatchCard.tsx": "the amounts of a distribution, being typed",
    "src/features/fund-payment-match/reconciliation_results/cards/useSplitEditor.ts": "the amounts of a split line, being typed",
}
# A string is matched first, so that a comment's opening inside one is no comment.
COMMENT = re.compile(
    r"""("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`)|/\*.*?\*/|(?<!:)//[^\n]*""", re.S
)
REDUCE = re.compile(r"\.reduce\s*(?:<[^(]*>)?\(")
# What adds something other than 1 (a count of rows) or a text.
ADDS = re.compile(r"""(?<!\+)\+(?!\+)(?!=?\s*(?:1\b|["'`]))""")
# `total += x`, `total = total + x`.
ADDED_IN_A_LOOP = re.compile(r"""\+=(?!\s*(?:1\b|["'`]))|\b([\w.]+)\s*=\s*\1\s*\+(?!\s*(?:1\b|["'`]))""")
STATUS_TYPE = re.compile(r"export type \w*Status =([^;]*);")
LIST = re.compile(r"\[[^\[\]]*\]")
WORD = re.compile(r"""["'](\w+)["']""")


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


def without_comments(text: str) -> str:
    """The text with its comments blanked, every line kept in its place."""
    return COMMENT.sub(lambda found: found[1] or re.sub(r"[^\n]", " ", found[0]), text)


def call_text(text: str, opening: int) -> str:
    """The arguments of the call whose bracket opens at `opening`."""
    depth = 0
    for at in range(opening, len(text)):
        depth += {"(": 1, ")": -1}.get(text[at], 0)
        if depth == 0:
            return text[opening + 1 : at]
    return text[opening + 1 :]


def sums_in(text: str) -> list[re.Match]:
    """Each `reduce` that adds and each figure added up in a loop, in the file's order."""
    calls = [(found, found.end() + len(call_text(text, found.end() - 1))) for found in REDUCE.finditer(text)]
    reduced = [found for found, end in calls if ADDS.search(text, found.end(), end)]
    looped = [
        found
        for found in ADDED_IN_A_LOOP.finditer(text)
        if not any(call.start() < found.start() < end for call, end in calls)
    ]
    return sorted([*reduced, *looped], key=re.Match.start)


def backend_statuses() -> set[str]:
    """Every value of a `...Status` type of the bindings."""
    types = STATUS_TYPE.findall(without_comments(BINDINGS.read_text(encoding="utf-8")))
    return {status for values in types for status in WORD.findall(values)}


def a8_logic_inside_files() -> list[str]:
    """The sums and the lists of statuses written in a feature file, whatever its kind."""
    statuses = backend_statuses()
    hits = []
    for path in sorted(FEATURES.rglob("*.ts*")):
        if is_test(path) or "__fixtures__" in path.parts:
            continue
        text = without_comments(path.read_text(encoding="utf-8"))

        def at(found: re.Match) -> str:
            return f"A8 {rel(path)}:{text.count(chr(10), 0, found.start()) + 1}"

        sums = sums_in(text)
        if rel(path) in TYPED_TOTALS:
            if not sums:
                hits.append(f"A8 {rel(path)}: no longer adds up {TYPED_TOTALS[rel(path)]} — drop it from TYPED_TOTALS")
            sums = sums[1:]
        hits += [f"{at(found)}: a figure added up in the frontend — the backend gives it (FE-5)" for found in sums]
        if path.suffix == ".ts":
            hits += [
                f"{at(found)}: a list of statuses in the frontend — the backend says what it decides (FE-5)"
                for found in LIST.finditer(text)
                if len(statuses.intersection(WORD.findall(found[0]))) > 1
            ]
    return hits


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

    hits = ratchet_files("A8", files, recorded) + a8_logic_inside_files()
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
