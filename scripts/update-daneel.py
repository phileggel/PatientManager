#!/usr/bin/env python3
"""update-daneel.py — takes the newest version of the daneel plugins (#1369).

  just update-daneel

Reads the newest `app--v*` tag of daneel on GitHub, pins it where the project does (the
`ref` of `.claude/settings.json`, the commit of each daneel action in
`.github/workflows/review.yml`), then updates the marketplace and both plugins and checks
them with daneel's own `pin-check.py`. With the pin already the newest, no file changes and
the plugins are still updated. The files it changed go through a pull request.

The owner runs it: the agent may not change `.claude/settings.json`.
Exit codes: 0 up to date; 1 refused or failed, the reason on stderr.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

import usage_log

ROOT = Path(__file__).resolve().parents[1]
SETTINGS = ROOT / ".claude" / "settings.json"
WORKFLOW = ROOT / ".github" / "workflows" / "review.yml"
REPO = "phileggel/daneel"
PLUGINS = ("flow@daneel", "app@daneel")

# `^{}` names the commit of an annotated tag, which an action is pinned to.
TAG = re.compile(r"^([0-9a-f]{40})\trefs/tags/app--v(\d+)\.(\d+)\.(\d+)(\^\{\})?$", re.MULTILINE)
REF = re.compile(r'("ref":\s*")app--v[^"]+(")')
ACTION = re.compile(rf"({re.escape(REPO)}/plugins/app/actions/[\w-]+@)[0-9a-f]{{40}}(\s+# )app--v\S+")


class Refused(Exception):
    """Exit code 1; the message says why."""


def run(*command: str) -> str:
    try:
        done = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", timeout=180)
    except (OSError, subprocess.TimeoutExpired) as error:
        raise Refused(f"`{' '.join(command)}` did not run: {error}") from error
    if done.returncode != 0:
        raise Refused(f"`{' '.join(command)}` failed: {(done.stderr or done.stdout).strip()}")
    return done.stdout.strip()


def newest(listed: str) -> tuple[str, str]:
    """The newest `app--v*` tag of a `git ls-remote --tags`, and its commit."""
    commits: dict[tuple[int, ...], str] = {}
    for sha, major, minor, patch, peeled in TAG.findall(listed):
        version = (int(major), int(minor), int(patch))
        if peeled or version not in commits:
            commits[version] = sha
    if not commits:
        raise Refused(f"{REPO} has no `app--v*` tag")
    version = max(commits)
    return "app--v" + ".".join(map(str, version)), commits[version]


def pinned(file: Path, pin: re.Pattern, replacement: str) -> tuple[str, str]:
    """A file's text as it is, and with the pin replaced."""
    text = file.read_text(encoding="utf-8")
    after, count = pin.subn(replacement, text)
    if count == 0:
        raise Refused(f"{file.relative_to(ROOT)} pins no version of daneel")
    return text, after


def main() -> int:
    tag, commit = newest(run("git", "ls-remote", "--tags", f"https://github.com/{REPO}.git", "app--v*"))
    # Both are read before either is written: a refusal changes nothing.
    files = {
        SETTINGS: pinned(SETTINGS, REF, rf"\g<1>{tag}\g<2>"),
        WORKFLOW: pinned(WORKFLOW, ACTION, rf"\g<1>{commit}\g<2>{tag}"),
    }
    changed = [file for file, (before, after) in files.items() if before != after]
    for file in changed:
        file.write_text(files[file][1], encoding="utf-8")
        print(f"{file.relative_to(ROOT)}: {tag}")
    # Said before the plugins: a command that fails below leaves these files changed.
    print("To commit through a pull request." if changed else f"The project already pins {tag}.")

    # After the settings: Claude Code reads there the version the marketplace is added at.
    run("claude", "plugin", "marketplace", "add", f"{REPO}#{tag}", "--scope", "project")
    for plugin in PLUGINS:
        print(run("claude", "plugin", "update", plugin, "--scope", "project"))

    home = Path(os.environ.get("CLAUDE_CONFIG_DIR") or Path.home() / ".claude")
    version = tag.removeprefix("app--v")
    print(run(sys.executable, str(home / "plugins" / "cache" / "daneel" / "app" / version / "scripts" / "pin-check.py")))
    print("Restart the Claude Code session: an open one keeps the version it loaded.")
    return 0


if __name__ == "__main__":
    usage_log.start()
    try:
        sys.exit(main())
    except Refused as refusal:
        print(f"update-daneel: {refusal}", file=sys.stderr)
        sys.exit(1)
