"""Tests for scripts/prune-caches.py — run with `just test-scripts`."""

import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "prune-caches.py"

# `gh` answers the list from a file and logs each deletion.
GH = """#!/bin/sh
case "$*" in
  *DELETE*) [ -z "$REFUSE" ] || { echo "HTTP 403" >&2; exit 1; }; echo "${*##*/}" >> "$DELETED" ;;
  *) cat "$CACHES" ;;
esac
"""


def cache(number: int, key: str, day: int, ref: str = "refs/heads/main") -> dict:
    return {"id": number, "key": key, "ref": ref, "created_at": f"2026-12-{day:02}T10:00:00Z", "size_in_bytes": 1_000_000_000}


class PruneCaches(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        base = Path(tmp.name)
        self.deleted, self.listed = base / "deleted", base / "caches.json"
        gh = base / "gh"
        gh.write_text(GH, encoding="utf-8")
        gh.chmod(gh.stat().st_mode | stat.S_IEXEC)
        self.env = os.environ | {
            "PATH": f"{base}{os.pathsep}{os.environ['PATH']}",
            "CACHES": str(self.listed),
            "DELETED": str(self.deleted),
            "REFUSE": "",
        }

    def prune(self, *pages: list[dict], args: tuple[str, ...] = ()) -> tuple[subprocess.CompletedProcess, list[str]]:
        self.listed.write_text(json.dumps([{"actions_caches": page} for page in pages]), encoding="utf-8")
        result = subprocess.run([sys.executable, str(SCRIPT), *args], env=self.env, capture_output=True, text=True)
        return result, sorted(self.deleted.read_text(encoding="utf-8").split()) if self.deleted.exists() else []

    def test_1065_only_the_last_generation_of_each_cache_stays(self):
        result, deleted = self.prune(
            [
                cache(1, "v0-rust-backend-Linux-x64-55590f80-28d376a2", 20),
                cache(2, "v0-rust-backend-Linux-x64-55590f80-4f2578e0", 24),
            ],
            [
                cache(3, "v0-rust-backend-Linux-x64-55590f80-3542aa5c", 22),
                cache(4, "v0-rust-e2e-Linux-x64-55590f80-3542aa5c", 22),
                cache(5, "v0-rust-e2e-Windows_NT-x64-4e92d04a-28d376a2", 20),
            ],
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(deleted, ["1", "3"])
        self.assertIn("kept 3 caches, 3.0 GB", result.stdout)

    def test_1065_a_new_toolchain_replaces_the_cache_of_the_last(self):
        _, deleted = self.prune(
            [cache(1, "v0-rust-build-Linux-x64-aaaaaaaa-28d376a2", 20), cache(2, "v0-rust-build-Linux-x64-bbbbbbbb-28d376a2", 21)]
        )
        self.assertEqual(deleted, ["1"])

    def test_1065_another_ref_and_a_key_with_no_hash_are_left_alone(self):
        _, deleted = self.prune(
            [
                cache(1, "sqlx-cli-0.9.0-Linux-X64", 20),
                cache(2, "sqlx-cli-0.9.1-Linux-X64", 21),
                cache(3, "node-cache-Linux-x64-npm-0e57f643c6a1", 20, ref="refs/pull/7/merge"),
                cache(4, "node-cache-Linux-x64-npm-1e57f643c6a1", 21),
            ]
        )
        self.assertEqual(deleted, [])

    def test_1065_a_dry_run_deletes_nothing(self):
        result, deleted = self.prune([cache(1, "a-11111111", 20), cache(2, "a-22222222", 21)], args=("--dry-run",))
        self.assertEqual(deleted, [])
        self.assertIn("would delete a-11111111", result.stdout)

    def test_1065_a_refused_deletion_fails(self):
        self.env["REFUSE"] = "1"
        result, _ = self.prune([cache(1, "a-11111111", 20), cache(2, "a-22222222", 21)])
        self.assertEqual(result.returncode, 1)
        self.assertIn("HTTP 403", result.stderr)


if __name__ == "__main__":
    unittest.main()
