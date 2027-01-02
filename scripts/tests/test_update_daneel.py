"""Tests for scripts/update-daneel.py — run with `just test-scripts`."""

import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
OLD, NEW, TAG_OBJECT = "a" * 40, "b" * 40, "c" * 40

SETTINGS = '{{\n  "extraKnownMarketplaces": {{\n    "daneel": {{ "source": {{ "repo": "phileggel/daneel", "ref": "{}" }} }}\n  }}\n}}\n'
WORKFLOW = (
    "      - uses: actions/checkout@" + "d" * 40 + "  # v7.0.1\n"
    "      - uses: phileggel/daneel/plugins/app/actions/lanes@{0}  # {1}\n"
    "      - uses: phileggel/daneel/plugins/app/actions/checks@{0}  # {1}\n"
    "      - uses: phileggel/daneel/plugins/app/actions/review@{0}  # {1}\n"
)
# 0.9.0 comes last as text, 0.10.0 as a version.
TAGS = f"{OLD}\trefs/tags/app--v0.9.0\n{TAG_OBJECT}\trefs/tags/app--v0.10.0\n{NEW}\trefs/tags/app--v0.10.0^{{}}\n"

GIT = '#!/bin/sh\n[ -z "$OFFLINE" ] || { echo "Could not resolve host: github.com" >&2; exit 128; }\ncat "$TAGS"\n'
# Each call is logged with the version the settings ask for at that moment.
CLAUDE = '#!/bin/sh\necho "$* @ $(grep -o "app--v[0-9.]*" .claude/settings.json)" >> "$CALLS"\n[ -z "$REFUSE" ] || { echo "no such plugin" >&2; exit 1; }\n'
PIN_CHECK = "import sys\nprint('pins checked')\nsys.exit(0)\n"


class UpdateDaneel(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        base = Path(tmp.name)
        # A project of its own: the script finds its files from where it stands.
        self.root, bin_folder, home = base / "project", base / "bin", base / "home"
        self.settings = self.root / ".claude" / "settings.json"
        self.workflow = self.root / ".github" / "workflows" / "review.yml"
        check = home / "plugins" / "cache" / "daneel" / "app" / "0.10.0" / "scripts" / "pin-check.py"
        for folder in (self.root / "scripts", bin_folder, self.settings.parent, self.workflow.parent, check.parent):
            folder.mkdir(parents=True)
        for script in ("update-daneel.py", "usage_log.py"):
            shutil.copy(SCRIPTS / script, self.root / "scripts")
        check.write_text(PIN_CHECK, encoding="utf-8")
        for name, body in (("git", GIT), ("claude", CLAUDE)):
            tool = bin_folder / name
            tool.write_text(body, encoding="utf-8")
            tool.chmod(tool.stat().st_mode | stat.S_IEXEC)
        (base / "tags").write_text(TAGS, encoding="utf-8")
        self.calls = base / "calls"
        self.env = os.environ | {
            "PATH": f"{bin_folder}{os.pathsep}{os.environ['PATH']}",
            "CLAUDE_CONFIG_DIR": str(home),
            "TAGS": str(base / "tags"),
            "CALLS": str(self.calls),
            "OFFLINE": "",
            "REFUSE": "",
            "USAGE_LOG": "off",
        }
        self.pin("app--v0.9.0", OLD)

    def pin(self, tag: str, commit: str) -> None:
        self.settings.write_text(SETTINGS.format(tag), encoding="utf-8")
        self.workflow.write_text(WORKFLOW.format(commit, tag), encoding="utf-8")

    def assert_pinned(self, tag: str, commit: str) -> None:
        self.assertEqual(self.settings.read_text(encoding="utf-8"), SETTINGS.format(tag))
        self.assertEqual(self.workflow.read_text(encoding="utf-8"), WORKFLOW.format(commit, tag))

    def update(self) -> subprocess.CompletedProcess:
        script = self.root / "scripts" / "update-daneel.py"
        return subprocess.run([sys.executable, str(script)], env=self.env, capture_output=True, text=True)

    def called(self) -> list[str]:
        return self.calls.read_text(encoding="utf-8").splitlines() if self.calls.exists() else []

    COMMANDS = [
        "plugin marketplace add phileggel/daneel#app--v0.10.0 --scope project @ app--v0.10.0",
        "plugin update flow@daneel --scope project @ app--v0.10.0",
        "plugin update app@daneel --scope project @ app--v0.10.0",
    ]

    def test_1369_the_newest_version_is_pinned_then_installed(self):
        result = self.update()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_pinned("app--v0.10.0", NEW)
        self.assertEqual(self.called(), self.COMMANDS)
        self.assertIn("pins checked", result.stdout)
        self.assertIn("Restart the Claude Code session", result.stdout)

    def test_1369_already_the_newest_changes_no_file_and_still_updates_the_plugins(self):
        self.pin("app--v0.10.0", NEW)
        written = [file.stat().st_mtime_ns for file in (self.settings, self.workflow)]
        result = self.update()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([file.stat().st_mtime_ns for file in (self.settings, self.workflow)], written)
        self.assertEqual(self.called(), self.COMMANDS)

    def test_1369_github_unreachable_fails_and_changes_nothing(self):
        self.env["OFFLINE"] = "1"
        result = self.update()
        self.assertEqual(result.returncode, 1)
        self.assertIn("Could not resolve host", result.stderr)
        self.assert_pinned("app--v0.9.0", OLD)
        self.assertEqual(self.called(), [])

    def test_1369_a_file_with_no_pin_is_refused_before_the_other_is_written(self):
        self.workflow.write_text("jobs: {}\n", encoding="utf-8")
        result = self.update()
        self.assertEqual(result.returncode, 1)
        self.assertIn("review.yml pins no version", result.stderr)
        self.assertEqual(self.settings.read_text(encoding="utf-8"), SETTINGS.format("app--v0.9.0"))
        self.assertEqual(self.called(), [])

    def test_1369_a_refused_update_fails_with_its_reason(self):
        self.env["REFUSE"] = "1"
        result = self.update()
        self.assertEqual(result.returncode, 1)
        self.assertIn("no such plugin", result.stderr)
        self.assertIn("To commit through a pull request", result.stdout)


if __name__ == "__main__":
    unittest.main()
