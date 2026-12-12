#!/usr/bin/env python3
"""Enforce the project's own architecture rules, the ones a script can check.

    python3 scripts/arch-check.py                    # check, exit 1 on any violation
    python3 scripts/arch-check.py --write-allowlist  # shrink arch-allowlist.json to today's state

  A8  business logic lives in Rust; the frontend renders (TODO-016). A feature
      `.ts` file that is not a hook, a gateway, a store, a types file, a
      presenter or a style file is a logic file: no new one may appear.
      Sorting a list by a clicked column and filtering it by a search box are
      display state and stay in hooks (owner, 2026-10-05)
  A10 a test mocks the gateway and the snackbar store, never a rendered `ui/`
      component: a stand-in hid #807 and #808 (test-rules, #820)

The other architecture rules are common ones: daneel's `arch-check.py` checks them
(docs/workflow.md). A10 stays because that script does not see a mock of a `ui/`
folder (`@/ui/components/button`), the way this project imports its components (#874).

A8 has debt today: its files are frozen in the allowlist. A10 holds everywhere and
fails on the first violation.

Known blind spots: logic written inside a hook, a presenter or a types file, which no
file name reveals (A8: each feature's audit covers it); a `vi.doMock` or a relative path
into `ui/` (A10 reads `vi.mock("@/ui/components…")` only).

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
# A10 — a `vi.mock` of a `ui/` module; the snackbar store is a side-effect sink, not a rendered component.
MOCKED_UI = re.compile(r"""vi\.mock\(\s*["'](@/ui/components[^"']*)["']""")
UI_MOCKS_ALLOWED = ("@/ui/components/snackbar",)
# A8 — the kinds of feature `.ts` file that render, hold UI state or talk to the backend.
DISPLAY_FILE = re.compile(r"^(index|gateway|types)\.ts$|[sS]tore\.ts$|\.types\.ts$|\.styles\.ts$|[pP]resenter\.ts$")


def without_comments(line: str) -> str:
    """Drop a trailing `//` comment and whole-line block-comment continuations.

    A `//` inside a string literal (a URL in a `title="…"`) is not a comment:
    the line is scanned quote by quote, so what follows the string stays.
    """
    stripped = line.lstrip()
    if stripped.startswith(("//", "/*", "*")):
        return ""
    quote = None
    index = 0
    while index < len(line):
        char = line[index]
        if quote:
            if char == "\\":
                index += 2
                continue
            if char == quote:
                quote = None
        elif char in "\"'`":
            quote = char
        elif line.startswith("//", index):
            return line[:index]
        index += 1
    return line


def code_only(source: str) -> str:
    """The source with its comments blanked, line count kept: a commented-out mock never counts."""
    return "\n".join(without_comments(line) for line in source.splitlines())


def rel(path: Path) -> str:
    return path.relative_to(ROOT).as_posix()


def is_test(path: Path) -> bool:
    return ".test." in path.name or ".spec." in path.name or "__preview__" in path.parts


# --- rules -----------------------------------------------------------------


def mocked_ui_components(source: str) -> list[int]:
    """Lines of the `vi.mock` calls that replace a rendered `ui/` component (A10)."""
    source = code_only(source)
    return [
        source.count("\n", 0, match.start()) + 1
        for match in MOCKED_UI.finditer(source)
        if match.group(1) not in UI_MOCKS_ALLOWED
    ]


def a10_tests_render_the_real_ui() -> list[str]:
    hits = []
    for path in sorted(FRONTEND.rglob("*.ts*")):
        if path.suffix not in (".ts", ".tsx") or not is_test(path) or "node_modules" in path.parts:
            continue
        for number in mocked_ui_components(path.read_text(encoding="utf-8")):
            hits.append(f"A10 {rel(path)}:{number}: a test replaces a rendered ui/ component — render the real one (#820)")
    return hits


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

    hits = ratchet_files("A8", files, recorded) + a10_tests_render_the_real_ui()
    if hits:
        print(f"❌ architecture check: {len(hits)} violation(s)")
        for hit in hits:
            print(f"   {hit}")
        return 1
    print(f"✅ architecture check: A8 and A10 hold (frozen debt: {len(recorded)} frontend logic files)")
    return 0


if __name__ == "__main__":
    import usage_log

    usage_log.start()
    sys.exit(main())
