#!/usr/bin/env python3
"""screens-page.py — the screens a pull request moved, on one page for the owner (#842).

Reads the comment CI's `Screens` check left on the pull request, downloads the captures of
the two runs it compared, and shows each screen beyond the threshold: main's, the pull
request's, and where they differ; of a screen no longer captured, main's alone. The page holds its images: it opens anywhere, offline.

Use:  python3 scripts/screens-page.py PR [--out FILE] [--no-open]
      FILE defaults to ~/Downloads/screens-PR.html (a snap browser cannot read /tmp)
Exit: 0 written · 1 refused (the reason printed)
"""

from __future__ import annotations

import argparse
import base64
import json
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from html import escape
from pathlib import Path

import usage_log

MARK = "<!-- tauri-ci:screens -->"
# A screen that moved: its share beyond the threshold, or none when it is no longer captured.
ROW = re.compile(r"(?m)^\| ([\w-]+) \| `([^`]+\.png)` \| ((?:[\d.]+ %)?) *\| (?!new )(?=\S)(?!\|)")

STYLE = """
body { font: 16px system-ui, sans-serif; margin: 24px; background: #fff; color: #1c1b1f }
.sides { display: grid; grid-template-columns: 1fr 1fr; gap: 16px }
figure { margin: 0 } figcaption { font-weight: 600; margin: 8px 0 }
img { width: 100%; display: block; border: 1px solid #999; box-sizing: border-box }
.diff { position: relative; isolation: isolate; filter: brightness(6); max-width: 50% }
.diff img { border: 0 } .diff img + img { position: absolute; inset: 0; mix-blend-mode: difference }
"""


class Refused(Exception):
    """No page can be made; the message says why."""


@dataclass
class Comparison:
    before: str  # main's run
    after: str  # the pull request's run
    screens: list[tuple[str, str, str]]  # platform, file, share of the pixels that differ, "" when no longer captured
    image_note: str  # the runner image moved: every screen may have


def read_comment(body: str) -> Comparison:
    before = re.search(r"compared with \[run (\d+)\]", body)
    after = re.search(r"\[this run\]\(\S+/runs/(\d+)\)", body)
    if not before or not after:
        raise Refused("the Screens comment names no run of main to compare with")
    note = re.search(r"(?m)^The runner image changed.*$", body)
    return Comparison(before[1], after[1], ROW.findall(body), note[0] if note else "")


def data_uri(png: bytes) -> str:
    return "data:image/png;base64," + base64.b64encode(png).decode()


def _image(root: Path, side: str, platform: str, screen: str) -> str:
    path = root / side / f"e2e-output-{platform}" / screen
    if not path.is_file():
        raise Refused(f"the {side} capture of {screen} ({platform}) is not in its run")
    return data_uri(path.read_bytes())


def render(number: str, found: Comparison, root: Path) -> str:
    sections = []
    for platform, screen, share in found.screens:
        before = _image(root, "before", platform, screen)
        if not share:
            sections.append(
                f"<section><h2>{escape(screen)} ({escape(platform)}): no longer captured</h2>"
                f'<div class="sides"><figure><figcaption>main</figcaption><img alt="main" src="{before}"></figure></div></section>'
            )
            continue
        after = _image(root, "after", platform, screen)
        sections.append(
            f"<section><h2>{escape(screen)} ({escape(platform)}): {escape(share)} of the pixels differ</h2>"
            f'<div class="sides"><figure><figcaption>main</figcaption><img alt="main" src="{before}"></figure>'
            f'<figure><figcaption>PR #{escape(number)}</figcaption><img alt="pull request" src="{after}"></figure></div>'
            "<p>Where they differ (black: identical)</p>"
            f'<div class="diff"><img alt="" src="{before}"><img alt="the difference" src="{after}"></div></section>'
        )
    return (
        f'<!DOCTYPE html><html lang="en"><meta charset="utf-8"><title>Screens of PR #{escape(number)}</title>'
        f"<style>{STYLE}</style><h1>PR #{escape(number)}: {len(sections)} screen(s) differ from main</h1>"
        f"<p>{escape(found.image_note)}</p>{''.join(sections)}</html>"
    )


def _gh(*args: str) -> str:
    done = subprocess.run(["gh", *args], capture_output=True, text=True, timeout=300)
    if done.returncode != 0:
        raise Refused(f"gh {args[0]} {args[1]}: {done.stderr.strip()}")
    return done.stdout


def fetch(number: str, root: Path) -> Comparison:
    """The comparison of the pull request's last commit, its captures under `root`."""
    pull = json.loads(_gh("pr", "view", number, "--json", "comments,headRefOid"))
    bodies = [
        c["body"] for c in pull["comments"]
        if c["author"]["login"] == "github-actions" and c["body"].startswith(MARK)
    ]
    if not bodies:
        raise Refused(f"PR #{number} has no Screens comment")
    found = read_comment(bodies[-1])
    if not found.screens:
        raise Refused(f"no screen of PR #{number} differs beyond the threshold")
    compared = json.loads(_gh("run", "view", found.after, "--json", "headSha"))["headSha"]
    if compared != pull["headRefOid"]:
        raise Refused(f"the Screens comment is about {compared[:8]}, not the last commit: wait for its checks")
    for side, run in (("before", found.before), ("after", found.after)):
        for platform in sorted({platform for platform, _, _ in found.screens}):
            name = f"e2e-output-{platform}"
            _gh("run", "download", run, "-n", name, "-D", str(root / side / name))
    return found


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("number", metavar="PR", type=int)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--no-open", action="store_true")
    args = parser.parse_args()
    out = args.out or Path.home() / "Downloads" / f"screens-{args.number}.html"
    try:
        with tempfile.TemporaryDirectory() as folder:
            html = render(str(args.number), fetch(str(args.number), Path(folder)), Path(folder))
        out.write_text(html, encoding="utf-8")
    except (Refused, OSError, subprocess.TimeoutExpired) as error:
        print(f"❌ {error}", file=sys.stderr)
        return 1
    print(f"✅ {out}")
    if not args.no_open and shutil.which("xdg-open"):
        subprocess.Popen(["xdg-open", str(out)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return 0


if __name__ == "__main__":
    usage_log.start()
    sys.exit(main())
