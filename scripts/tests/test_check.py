"""Tests for scripts/check.py — run with `just test-scripts`."""

import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("check", Path(__file__).resolve().parents[1] / "check.py")
check = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = check
SPEC.loader.exec_module(check)

REPO = Path("/repo")


class SqlxDatabaseUrl(unittest.TestCase):
    def test_defaults_to_the_check_database_of_the_clone(self):
        self.assertEqual(check.sqlx_database_url(REPO, {}), "sqlite:/repo/src-tauri/.local/dev_check.sqlite")

    def test_an_empty_variable_counts_as_unset(self):
        self.assertEqual(
            check.sqlx_database_url(REPO, {"DATABASE_URL": ""}), "sqlite:/repo/src-tauri/.local/dev_check.sqlite"
        )

    def test_the_caller_s_database_url_wins(self):
        self.assertEqual(check.sqlx_database_url(REPO, {"DATABASE_URL": "sqlite:/ci/db.sqlite"}), "sqlite:/ci/db.sqlite")


class SqlxCheckDbMissing(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)

    def create_check_db(self):
        path = self.repo / check.SQLX_CHECK_DB
        path.parent.mkdir(parents=True)
        path.touch()

    def test_a_fresh_clone_has_no_check_database(self):
        self.assertTrue(check.sqlx_check_db_missing(self.repo, {}))

    def test_a_created_check_database_is_found(self):
        self.create_check_db()
        self.assertFalse(check.sqlx_check_db_missing(self.repo, {}))

    def test_the_caller_s_database_is_not_second_guessed(self):
        self.assertFalse(check.sqlx_check_db_missing(self.repo, {"DATABASE_URL": "sqlite:/ci/db.sqlite"}))


class ClippyRuns(unittest.TestCase):
    """#1080: clippy reads the library without `dev-fixtures`, then the tests behind it."""

    def backend_group(self, failing=None):
        runner = check.QualityChecker(backend_only=True, skip_tests=True)
        ran = []

        def run_step(name, cmd, **_):
            ran.append(cmd)
            return name != failing

        runner.run_step = run_step
        runner.check_sqlx = lambda: None
        runner._run_backend_group()
        return runner.metrics["clippy"], [cmd for cmd in ran if "clippy" in cmd]

    def test_the_library_is_read_without_the_feature_and_the_tests_with_it(self):
        metric, runs = self.backend_group()
        self.assertEqual(metric, check.STATUS_PASS)
        self.assertEqual([("--features" in cmd) for cmd in runs], [False, True])

    def test_either_red_run_is_red_and_hides_no_other(self):
        for name, _ in check.CLIPPY_RUNS:
            metric, runs = self.backend_group(failing=name)
            self.assertEqual((metric, len(runs)), (check.STATUS_PENDING, 2), name)


class FormatRecipe(unittest.TestCase):
    def test_1090_just_format_fixes_what_each_clippy_run_reads(self):
        recipe = (Path(__file__).resolve().parents[2] / "justfile").read_text(encoding="utf-8").split("\nformat:")[1].split("\n\n")[0]
        fixes = [set(run.split(";")[0].split()) for run in recipe.split("cargo clippy --fix")[1:]]
        for name, command in check.CLIPPY_RUNS:
            scope = set(command[2 : command.index("--")])
            self.assertTrue(any(scope == fix - {"--allow-dirty", "--quiet", "&&"} for fix in fixes), name)


if __name__ == "__main__":
    unittest.main()
