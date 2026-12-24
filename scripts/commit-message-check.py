#!/usr/bin/env python3
"""commit-message-check.py — the commit rules of docs/commit-rules.md, for the hook, `just harness` and CI.

  format   `type: description`, `type(scope): description`, `!` for a breaking change
  title    at most 72 characters, no trailing period
  body     at most 5 lines (empty lines and `BREAKING CHANGE:` footers aside),
           no `Co-Authored-By`
  privacy  no SSN or IBAN with valid check digits (scripts/privacy-check.py)

A `fixup! <title>` commit is judged by the title it names: `merge.py` folds it. A
bot's commit (`…[bot]@…`) is held to the format alone, which the changelog is read
from: its title and body are generated. A finding never prints the message, which may
hold the data it is refused for.

Use:
  python3 scripts/commit-message-check.py --message FILE   # one message (commit-msg)
  python3 scripts/commit-message-check.py --range A..B     # each commit of a range (harness, CI)
"""

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

FORMAT = re.compile(r"(feat|fix|docs|test|chore|refactor|ci)(\([^)]+\))?!?: .+")
TITLE_MAX = 72
BODY_MAX = 5


def message_findings(message: str, bot: bool = False) -> list[str]:
    """What the format rules refuse in a message; the privacy check is `privacy_findings`."""
    title, _, body = message.partition("\n")
    title = title.removeprefix("fixup! ")
    findings = []
    if not FORMAT.match(title):
        findings.append("the title is not `type: description`, `type(scope): description` or `type!: description`")
    if bot:
        return findings
    if len(title) > TITLE_MAX:
        findings.append(f"the title is longer than {TITLE_MAX} characters ({len(title)})")
    if title.rstrip().endswith("."):
        findings.append("the title ends with a period")
    lines = [line for line in body.splitlines() if line and not line.startswith("BREAKING CHANGE:")]
    if len(lines) > BODY_MAX:
        findings.append(f"the body is longer than {BODY_MAX} lines ({len(lines)})")
    if any(line.lower().startswith("co-authored-by:") for line in lines):
        findings.append("the message has a Co-Authored-By line")
    return findings


def privacy_findings(message: str) -> list[str]:
    check = [sys.executable, str(Path(__file__).with_name("privacy-check.py")), "--stdin"]
    env = os.environ | {"PYTHONUTF8": "1"}
    result = subprocess.run(check, input=message, capture_output=True, encoding="utf-8", env=env)
    if result.returncode == 0:
        return []
    return [result.stderr.strip() or f"privacy-check.py failed ({result.returncode})"]


def file_findings(path: str) -> list[str]:
    text = Path(path).read_text(encoding="utf-8", errors="replace")
    message = "\n".join(line for line in text.splitlines() if not line.startswith("#"))
    message = re.sub(r"\A(?:[ \t]*\n)+", "", message)  # as git does; an indented title stays one
    if not message.strip():
        return []  # git itself refuses an empty message
    return message_findings(message) + privacy_findings(text)


def git(*args: str) -> str:
    return subprocess.run(["git", *args], stdout=subprocess.PIPE, encoding="utf-8", errors="replace", check=True).stdout


def range_findings(commits: str) -> list[str]:
    """`--no-merges` leaves out the merge commit GitHub creates for a pull request."""
    findings = []
    for sha in git("rev-list", "--no-merges", commits).split():
        author, _, message = git("log", "-1", "--format=%ae%n%B", sha).partition("\n")
        bot = "[bot]@" in author
        found = message_findings(message, bot) + ([] if bot else privacy_findings(message))
        findings += [f"{sha[:12]} — {finding}" for finding in found]
    return findings


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--message", metavar="FILE", help="check one commit message")
    mode.add_argument("--range", metavar="A..B", help="check each commit of a range")
    args = parser.parse_args()

    findings = file_findings(args.message) if args.message else range_findings(args.range)
    for finding in findings:
        print(f"❌ {finding}", file=sys.stderr)
    return 1 if findings else 0


if __name__ == "__main__":
    import usage_log

    usage_log.start()
    sys.exit(main())
