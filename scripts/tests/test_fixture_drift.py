"""Tests for scripts/fixture-drift.sh — run with `just test-scripts`."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "fixture-drift.sh"


class FixtureDrift(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        self.fixtures = self.repo / "src-tauri" / "tests" / "fixtures" / "bank_pdf"
        self.fixtures.mkdir(parents=True)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.git("init", "-q", "-b", "main")
        (self.fixtures / "one.pdf").write_text("one")
        (self.fixtures / "one.expected.json").write_text("{}")
        (self.fixtures / "one.xlsx").write_text("one")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "chore: start")

    def git(self, *args: str) -> None:
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.hooksPath=/dev/null"]
        subprocess.run(["git", *identity, *args], cwd=self.repo, env=self.env, check=True, capture_output=True)

    def drift(self) -> subprocess.CompletedProcess:
        return subprocess.run(["bash", str(SCRIPT)], cwd=self.repo, env=self.env, capture_output=True, text=True)

    def test_ifc_041_the_committed_fixtures_pass(self):
        result = self.drift()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_ifc_041_a_fixture_whose_content_moved_fails(self):
        for name in ("one.expected.json", "one.xlsx"):
            with self.subTest(name):
                fixture = self.fixtures / name
                committed = fixture.read_text()
                fixture.write_text("moved")
                result = self.drift()
                fixture.write_text(committed)
                self.assertEqual(result.returncode, 1)

    def test_ifc_064_a_pdf_whose_bytes_moved_passes(self):
        (self.fixtures / "one.pdf").write_text("another id")
        result = self.drift()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_1051_a_generated_file_never_committed_fails_and_is_named(self):
        for name in ("two.expected.json", "two.pdf"):
            with self.subTest(name):
                generated = self.fixtures / name
                generated.write_text("two")
                result = self.drift()
                generated.unlink()
                self.assertEqual(result.returncode, 1)
                self.assertIn(name, result.stderr)

    def test_1051_a_generated_file_that_gitignore_hides_fails(self):
        (self.repo / ".gitignore").write_text("*.pdf\n")
        (self.fixtures / "two.pdf").write_text("two")
        self.assertEqual(self.drift().returncode, 1)


if __name__ == "__main__":
    unittest.main()
