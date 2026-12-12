#!/usr/bin/env python3
"""Every document has one location, every rule one home (TODO-015).

Four checks against drift:

1. The doc map. `docs/README.md` lists each kind of document with its locations
   (backticked paths, relative to `docs/`). Every tracked Markdown file must sit in
   a listed location, every listed location must exist, and the Rules kind holds
   exactly the `*-rules.md` files.
2. Rule homes. A rule is defined where its ID opens a line followed by an em
   dash — `**B24** —`, `## E11 —`, `**BAS-010 (R1) —`.
   Anywhere else an ID is a mention. One ID defined in two places fails: the copy is
   removed and the other document links to the home.
3. The agentic setup (FLOW-036). `docs/agentic-setup.md` gives one list item to each
   piece, opened by its backticked path. Every script, skill, agent prompt, git
   hook and Claude Code hook that exists is listed once, and everything listed exists.
4. Guide ceilings (FLOW-044). `guide-ceilings.json` records the length in lines each
   guide may not exceed — `CLAUDE.md`, the workflow, the setup document, the rules
   docs, every prompt. A guide past its ceiling fails; a skill or agent prompt with no
   recorded ceiling holds at most 120 lines. A ceiling only goes down:
   `--lower-ceilings` follows the guides that shrank; raising one is the owner's.

Use: python3 scripts/rule-homes.py [--lower-ceilings]
"""

import fnmatch
import json
import posixpath
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAP = "docs/README.md"
DEFINITION = re.compile(
    r"^(?:\*\*([A-Z]{1,3}\d+)\*\* —"
    r"|#{2,3} ([A-Z]{1,3}\d+) —"
    r"|\*\*([A-Z]{3}-\d{3}[A-Z]?)(?: \([^)]*\))? —)"
)
KIND = re.compile(r"^- \*\*([^*]+)\*\* — (.*)$")
PATH = re.compile(r"`([^`\s]+(?:\.md|/))`")
SETUP = "docs/agentic-setup.md"
CEILINGS = "guide-ceilings.json"
GUIDES = (
    "CLAUDE.md",
    "docs/workflow.md",
    SETUP,
    "docs/*-rules.md",
    ".claude/skills/*/SKILL.md",
    ".claude/agents/*.md",
    ".claude/rules/*.md",
)
# What a skill or an agent prompt created without a recorded ceiling may hold (owner, 2026-10-11).
NEW_PROMPT_CEILING = 120
PROMPTS = (".claude/skills/*/SKILL.md", ".claude/agents/*.md")
PIECE = re.compile(r"^- `([^`\s]+)`")
SKILL = re.compile(r"(\.claude/skills/[^/]+/).+")


def defined_ids(text: str) -> list[str]:
    """The IDs a document defines, in order."""
    ids = []
    for line in text.splitlines():
        match = DEFINITION.match(line)
        if match:
            ids.append(next(group for group in match.groups() if group))
    return ids


def duplicates(found: dict[str, list[str]]) -> dict[str, list[str]]:
    """IDs defined more than once, with every place, sorted."""
    homes: dict[str, list[str]] = {}
    for path, ids in found.items():
        for rule_id in ids:
            homes.setdefault(rule_id, []).append(path)
    return {rule_id: sorted(paths) for rule_id, paths in homes.items() if len(paths) > 1}


def kinds(map_text: str) -> dict[str, list[str]]:
    """Each kind in the map with its locations, as repository paths.

    A kind is a `- **Kind** — …` bullet; its continuation lines belong to it.
    """
    found: dict[str, list[str]] = {}
    current = None
    for line in map_text.splitlines():
        match = KIND.match(line)
        if match:
            current = match.group(1)
            found[current] = []
            line = match.group(2)
        elif not line.startswith("  "):
            current = None
        if current:
            for raw in PATH.findall(line):
                path = posixpath.normpath(posixpath.join("docs", raw))
                found[current].append(path + "/" if raw.endswith("/") else path)
    return found


def unmapped(files: list[str], locations: list[str]) -> list[str]:
    """Markdown files that sit in no listed location."""
    return [
        f for f in files
        if f != MAP and not any(f == loc or (loc.endswith("/") and f.startswith(loc)) for loc in locations)
    ]


def misfiled(found: dict[str, list[str]], files: list[str]) -> list[str]:
    """Rules docs outside the Rules kind, and anything else inside it."""
    rules = set(found.get("Rules", []))
    problems = [f"{loc}: listed under Rules but not a *-rules.md" for loc in rules if not loc.endswith("-rules.md")]
    problems += [f"{f}: a *-rules.md not listed under Rules" for f in files if f.endswith("-rules.md") and f not in rules]
    return sorted(problems)


def _matches(path: str, patterns: tuple[str, ...]) -> bool:
    # fnmatchcase lets `*` cross a slash: compare the depth too, so `docs/*-rules.md` stays flat.
    return any(fnmatch.fnmatchcase(path, p) and path.count("/") == p.count("/") for p in patterns)


def guides(files: list[str]) -> list[str]:
    """The documents and prompts the agent works from, among `files`."""
    return sorted(f for f in files if _matches(f, GUIDES))


def guide_lengths(paths: list[str]) -> dict[str, int]:
    return {path: len((ROOT / path).read_text(encoding="utf-8").splitlines()) for path in paths}


def read_ceilings() -> dict[str, int]:
    return json.loads((ROOT / CEILINGS).read_text(encoding="utf-8"))


def ceiling_problems(lengths: dict[str, int], ceilings: dict[str, int]) -> list[str]:
    """Guides past their ceiling, new guides without one, ceilings without their guide."""
    problems = []
    for path, lines in sorted(lengths.items()):
        if path in ceilings:
            if lines > ceilings[path]:
                problems.append(
                    f"{path}: {lines} lines, over its ceiling of {ceilings[path]} — cut it;"
                    f" raising a ceiling in {CEILINGS} is the owner's decision"
                )
        elif not _matches(path, PROMPTS):
            problems.append(f"{path}: no ceiling — record its length with `python3 scripts/rule-homes.py --lower-ceilings`")
        elif lines > NEW_PROMPT_CEILING:
            problems.append(
                f"{path}: {lines} lines, over the {NEW_PROMPT_CEILING} a new skill or agent prompt may hold — cut it;"
                f" a higher ceiling in {CEILINGS} is the owner's decision"
            )
    problems += [f"{path}: a ceiling in {CEILINGS} for a guide that is gone" for path in sorted(ceilings) if path not in lengths]
    return problems


def lowered(lengths: dict[str, int], ceilings: dict[str, int]) -> dict[str, int]:
    """The ceilings after a pass that only lowers: a guide that shrank, a guide that is gone,
    and the length of a new guide that is not a prompt. Nothing is ever raised."""
    result = {path: min(ceiling, lengths[path]) for path, ceiling in ceilings.items() if path in lengths}
    result |= {path: lines for path, lines in lengths.items() if path not in ceilings and not _matches(path, PROMPTS)}
    return dict(sorted(result.items()))


def listed_pieces(setup_text: str) -> list[str]:
    """The paths the setup document gives a line to, in order: each opens a list item."""
    return [match.group(1) for line in setup_text.splitlines() if (match := PIECE.match(line))]


def setup_pieces(files: list[str]) -> list[str]:
    """The pieces that owe a line: scripts, skills (as their folder), agent prompts, hooks."""
    pieces = set()
    for f in files:
        skill = SKILL.fullmatch(f)
        if skill:
            pieces.add(skill.group(1))
        elif re.fullmatch(r"scripts/[^/]+|\.claude/agents/[^/]+\.md|\.claude/hooks/[^/]+", f):
            pieces.add(f)
        elif re.fullmatch(r"\.githooks/[^/.]+", f):
            pieces.add(f)
    return sorted(pieces)


def setup_problems(pieces: list[str], listed: list[str], exists) -> list[str]:
    """Pieces without a line, lines without their piece, and pieces listed twice."""
    problems = [f"{piece}: exists but has no line in {SETUP}" for piece in pieces if piece not in listed]
    problems += [f"{path}: listed in {SETUP} but missing" for path in dict.fromkeys(listed) if not exists(path)]
    problems += [f"{path}: listed twice in {SETUP}" for path in dict.fromkeys(listed) if listed.count(path) > 1]
    return problems


def tracked(*patterns: str) -> list[str]:
    out = subprocess.run(["git", "ls-files", *patterns], cwd=ROOT, capture_output=True, text=True, check=True)
    return [line for line in out.stdout.splitlines() if (ROOT / line).is_file()]


def spec_files(root: Path) -> list[str]:
    """The spec's files: a clone git ignores, and that CI does not have."""
    return sorted(path.relative_to(root).as_posix() for path in (root / "docs/spec").rglob("*.md"))


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    files = tracked("*.md")
    lengths = guide_lengths(guides(files))
    if argv == ["--lower-ceilings"]:
        ceilings = lowered(lengths, read_ceilings())
        (ROOT / CEILINGS).write_text(json.dumps(ceilings, indent=2) + "\n", encoding="utf-8")
        print(f"✅ {CEILINGS}: {len(ceilings)} ceilings, none raised")
        return 0
    if argv:
        print("usage: rule-homes.py [--lower-ceilings]", file=sys.stderr)
        return 2
    found = kinds((ROOT / MAP).read_text(encoding="utf-8"))
    locations = [loc for locs in found.values() for loc in locs]
    problems = [f"{loc}: listed in {MAP} but missing" for loc in locations if not (ROOT / loc).exists()]
    problems += [f"{f}: not in any location of {MAP}" for f in unmapped(files, locations)]
    problems += misfiled(found, files)

    documents = [f for f in files if f in ("CLAUDE.md", "ARCHITECTURE.md") or f.startswith(("docs/", ".claude/"))]
    documents += spec_files(ROOT)
    defined = {f: defined_ids((ROOT / f).read_text(encoding="utf-8")) for f in documents}
    problems += [f"{rule_id}: defined in {', '.join(paths)}" for rule_id, paths in sorted(duplicates(defined).items())]

    listed = listed_pieces((ROOT / SETUP).read_text(encoding="utf-8"))
    pieces = setup_pieces(tracked("scripts", ".claude", ".githooks"))
    problems += setup_problems(pieces, listed, exists=lambda path: (ROOT / path).exists())
    problems += ceiling_problems(lengths, read_ceilings())

    if problems:
        print(f"❌ rule homes: {len(problems)} problem(s)")
        for problem in problems:
            print(f"   {problem}")
        return 1
    print(f"✅ rule homes: {len(files)} documents mapped, every ID defined once, {len(pieces)} setup pieces listed")
    return 0


if __name__ == "__main__":
    # `python3 -I` leaves the script's folder off the path; usage_log lives there.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import usage_log

    usage_log.start()
    sys.exit(main())
