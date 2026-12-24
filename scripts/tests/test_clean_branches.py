"""Tests for scripts/clean-branches.sh — run with `just test-scripts`."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "clean-branches.sh"


class CleanBranches(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        self.repo = self.base / "repo"
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")} | {"USAGE_LOG": "off"}
        self.git("init", "-q", "--bare", "-b", "main", str(self.base / "remote.git"), cwd=self.base)
        self.git("clone", "-q", str(self.base / "remote.git"), str(self.repo), cwd=self.base)
        self.git("commit", "-q", "--allow-empty", "-m", "chore: start")
        self.git("push", "-q", "-u", "origin", "HEAD:main")

    def git(self, *args: str, cwd: Path | None = None) -> str:
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.hooksPath=/dev/null"]
        command = ["git", *identity, *args]
        return subprocess.run(command, cwd=cwd or self.repo, env=self.env, check=True, capture_output=True, text=True).stdout

    def branch(self, name: str, *, pushed: bool = True, gone: bool = False) -> None:
        self.git("branch", name, "main")
        if pushed:
            self.git("push", "-q", "-u", "origin", name)
        if gone:
            self.git("push", "-q", str(self.base / "remote.git"), "--delete", name)

    def clean(self) -> subprocess.CompletedProcess:
        return subprocess.run(["bash", str(SCRIPT)], cwd=self.repo, env=self.env, capture_output=True, text=True)

    def branches(self) -> set[str]:
        return set(self.git("for-each-ref", "refs/heads", "--format=%(refname:short)").split())

    def test_1031_only_the_branches_whose_remote_is_gone_are_deleted(self):
        self.branch("feat/merged", gone=True)
        self.branch("fix/merged", gone=True)
        self.branch("feat/open")
        self.branch("feat/local", pushed=False)
        result = self.clean()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.branches(), {"main", "feat/open", "feat/local"})

    def test_1031_a_branch_checked_out_here_or_in_a_worktree_stays(self):
        self.branch("feat/here", gone=True)
        self.branch("feat/worktree", gone=True)
        self.branch("feat/merged", gone=True)
        self.git("checkout", "-q", "feat/here")
        self.git("worktree", "add", "-q", str(self.base / "tree"), "feat/worktree")
        result = self.clean()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.branches(), {"main", "feat/here", "feat/worktree"})

    def test_1031_a_commit_title_that_says_gone_does_not_delete_its_branch(self):
        self.git("checkout", "-q", "-b", "feat/open")
        self.git("commit", "-q", "--allow-empty", "-m", "fix: a [remote: gone] b")
        self.git("push", "-q", "-u", "origin", "feat/open")
        self.git("checkout", "-q", "main")
        self.assertEqual(self.clean().returncode, 0)
        self.assertIn("feat/open", self.branches())

    def test_1031_nothing_to_delete_is_no_failure(self):
        self.assertEqual(self.clean().returncode, 0)

    def test_1031_a_failed_delete_is_reported_and_the_others_are_done(self):
        self.branch("feat/merged", gone=True)
        self.branch("fix/merged", gone=True)
        (self.repo / ".git" / "refs" / "heads" / "feat" / "merged.lock").touch()
        result = self.clean()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("feat/merged", result.stderr)
        self.assertEqual(self.branches(), {"main", "feat/merged"})

    def test_1031_a_remote_that_cannot_be_read_fails(self):
        self.git("remote", "set-url", "origin", str(self.base / "nowhere.git"))
        self.branch("feat/local", pushed=False)
        self.assertNotEqual(self.clean().returncode, 0)
        self.assertIn("feat/local", self.branches())


if __name__ == "__main__":
    unittest.main()
