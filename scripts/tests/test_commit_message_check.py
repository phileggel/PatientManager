"""Tests for scripts/commit-message-check.py — run with `just test-scripts`."""

import importlib.util
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "commit-message-check.py"
SPEC = importlib.util.spec_from_file_location("commit_message_check", SCRIPT)
check = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(check)


def synthetic_ssn() -> str:
    """Valid check digits, built here so that no such number stands in the repository."""
    body = "2990199999999"
    return f"{body}{97 - int(body) % 97:02d}"


class MessageRules(unittest.TestCase):
    def test_a_title_in_the_format_passes(self):
        for title in ("feat: a", "fix(ui): a", "refactor!: a", "ci: " + "a" * 68, "fixup! fix: a"):
            self.assertEqual(check.message_findings(title), [], title)

    def test_each_rule_refuses_its_own_fault(self):
        faults = {
            "Fixed the bug": "the title is not",
            "squash! fix: a": "the title is not",
            "ci: " + "a" * 69: "longer than 72 characters (73)",
            "fix: a. ": "ends with a period",
            "fix: a\n\n" + "line\n" * 6: "longer than 5 lines (6)",
            "fix: a\n\nco-authored-by: B": "Co-Authored-By",
        }
        for message, expected in faults.items():
            findings = check.message_findings(message)
            self.assertEqual(len(findings), 1, message)
            self.assertIn(expected, findings[0])

    def test_empty_lines_and_breaking_change_footers_are_not_counted(self):
        self.assertEqual(check.message_findings("fix: a\n\n" + "line\n\n" * 5 + "BREAKING CHANGE: b\n"), [])

    def test_a_fixup_is_judged_by_the_title_it_names(self):
        self.assertEqual(check.message_findings("fixup! ci: " + "a" * 68), [])
        self.assertEqual(len(check.message_findings("fixup! Fixed the bug")), 1)

    def test_a_bot_is_held_to_the_format_alone(self):
        generated = "chore: " + "a" * 90 + ".\n\n" + "note\n" * 40
        self.assertEqual(check.message_findings(generated, bot=True), [])
        self.assertEqual(len(check.message_findings("Bump a", bot=True)), 1)


class InARepository(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")} | {"CI": "true"}
        self.git("init", "-q", "-b", "main")
        self.commit("chore: start")
        self.git("tag", "base")

    def git(self, *args: str) -> None:
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.hooksPath=/dev/null"]
        subprocess.run(["git", *identity, *args], cwd=self.repo, env=self.env, check=True, capture_output=True)

    def commit(self, message: str, author: str = "t <t@example.com>") -> None:
        self.git("commit", "-q", "--allow-empty", "--author", author, "-m", message)

    def run_check(self, *args: str) -> subprocess.CompletedProcess:
        return subprocess.run([sys.executable, str(SCRIPT), *args], cwd=self.repo, env=self.env, capture_output=True, text=True)

    def test_1030_a_range_refuses_an_ssn_and_never_prints_it(self):
        self.commit("fix: a")
        self.assertEqual(self.run_check("--range", "base..HEAD").returncode, 0)
        for message in (f"fix: a {synthetic_ssn()}", f"fix: a\n\n{synthetic_ssn()}"):
            self.commit(message)
            result = self.run_check("--range", "HEAD~1..HEAD")
            self.assertEqual(result.returncode, 1)
            self.assertIn("SSN", result.stderr)
            self.assertNotIn(synthetic_ssn(), result.stdout + result.stderr)

    def test_a_range_checks_every_commit_and_knows_a_bot_by_its_address(self):
        self.commit("Fixed the bug")
        self.commit("chore: " + "a" * 90, author="dependabot[bot] <1+dependabot[bot]@users.noreply.github.com>")
        self.commit("fix: a")
        result = self.run_check("--range", "base..HEAD")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stderr.count("❌"), 1)

    def test_an_unknown_range_fails(self):
        self.assertNotEqual(self.run_check("--range", "nowhere..HEAD").returncode, 0)

    def test_a_message_file_is_read_without_git_s_comments(self):
        path = self.repo / "MSG"
        path.write_text("# a comment\nfix: a\n" + "# a comment\n" * 9, encoding="utf-8")
        self.assertEqual(self.run_check("--message", str(path)).returncode, 0)
        path.write_text(f"fix: a\n\n{synthetic_ssn()}\n", encoding="utf-8")
        self.assertEqual(self.run_check("--message", str(path)).returncode, 1)
        path.write_text(f"\nfix: a → b\n\n{synthetic_ssn()}\n", encoding="utf-8")  # git strips the blank line later
        self.assertEqual(self.run_check("--message", str(path)).returncode, 1)
        path.write_text("\n  fix: a\n", encoding="utf-8")
        self.assertEqual(self.run_check("--message", str(path)).returncode, 1)
        path.write_text("\n# a comment\n", encoding="utf-8")
        self.assertEqual(self.run_check("--message", str(path)).returncode, 0)


class Callers(unittest.TestCase):
    def test_1030_the_hook_and_ci_call_the_script(self):
        for caller in (".githooks/commit-msg", ".github/workflows/quality.yml"):
            self.assertIn("scripts/commit-message-check.py", (ROOT / caller).read_text(encoding="utf-8"), caller)


if __name__ == "__main__":
    unittest.main()
