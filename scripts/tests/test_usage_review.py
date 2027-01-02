"""Tests for scripts/usage-review.py — run with `just test-scripts`."""

import importlib.util
import os
import re
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SPEC = importlib.util.spec_from_file_location(
    "usage_review", Path(__file__).resolve().parents[1] / "usage-review.py"
)
usage_review = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(usage_review)

REPORT = """# Review of 1.2.3

## A first day

Finished: yes

## A fund pays

Finished: no — the statement was refused

## Findings

- blocking — procedures: the button does nothing (first/002.png)

## Leads on ergonomics

- procedures: the filter was never used

## Not covered

- The Windows build.

## Cost

2 runs, 6 minutes, 90,000 tokens.
"""
TITLES = ["A first day", "A fund pays"]


class TheRunIsApart(unittest.TestCase):
    """Nothing of the owner's session passes to the application under review."""

    def test_no_variable_leads_to_the_owners_session(self):
        owners = {"DBUS_SESSION_BUS_ADDRESS": "x", "WAYLAND_DISPLAY": "x", "DISPLAY": ":0",
                  "XDG_DATA_HOME": "/home/owner/.local/share", "HOME": "/home/owner",
                  "PATIENT_MANAGER_E2E_DB": "/home/owner/real.db"}
        with mock.patch.dict(os.environ, owners), tempfile.TemporaryDirectory() as folder:
            given = usage_review.isolated_environment(Path(folder), "fr")
        for name in ("DBUS_SESSION_BUS_ADDRESS", "WAYLAND_DISPLAY", "DISPLAY", "PATIENT_MANAGER_E2E_DB"):
            self.assertNotIn(name, given)
        self.assertFalse([name for name, value in given.items() if value.startswith("/home/owner")])
        self.assertEqual(given["XDG_DATA_HOME"], f"{folder}/home/.local/share")

    def test_a_used_folder_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "left").touch()
            with self.assertRaisesRegex(usage_review.Refused, "not empty"):
                usage_review.start(usage_review.Run(Path(folder)), Path(__file__))

    def test_an_application_that_is_missing_or_not_built_for_the_review_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            run = usage_review.Run(Path(folder) / "run")
            with self.assertRaisesRegex(usage_review.Refused, "no application"):
                usage_review.start(run, Path(folder) / "app-fr")
            with self.assertRaisesRegex(usage_review.Refused, "not an application"):
                usage_review.start(run, Path(__file__))

    def test_a_missing_program_is_named_before_anything_is_created(self):
        with tempfile.TemporaryDirectory() as folder:
            app = Path(folder) / "app-fr"
            app.touch()
            run = usage_review.Run(Path(folder) / "run")
            with (
                mock.patch.object(usage_review, "PROGRAMS", ("no-such-program",)),
                self.assertRaisesRegex(usage_review.Refused, "lacks no-such-program"),
            ):
                usage_review.start(run, app)
            self.assertFalse(run.folder.exists())

    def test_a_start_that_fails_leaves_nothing_behind(self):
        with tempfile.TemporaryDirectory() as folder:
            app = Path(folder) / "app-fr"
            app.touch()
            run = usage_review.Run(Path(folder) / "run")
            made = []

            def no_language(runtime, _):
                made.append(runtime)
                raise usage_review.Refused("no language")

            with (
                mock.patch.object(usage_review, "PROGRAMS", ()),
                mock.patch.object(usage_review, "make_locale", no_language),
                mock.patch.object(usage_review, "mounts_in", return_value=[]),
                self.assertRaisesRegex(usage_review.Refused, "no language"),
            ):
                usage_review.start(run, app)
            self.assertFalse(made[0].exists())

    def test_nothing_is_deleted_through_a_mount(self):
        with tempfile.TemporaryDirectory() as folder:
            kept = Path(folder) / "doc/owners-file"
            kept.parent.mkdir()
            kept.touch()
            with (
                mock.patch.object(usage_review, "mounts_in", return_value=[str(kept.parent)]),
                mock.patch.object(usage_review.subprocess, "run"),
                mock.patch.object(usage_review.time, "sleep"),
                self.assertRaisesRegex(usage_review.Refused, "still in use"),
            ):
                usage_review.remove(Path(folder))
            self.assertTrue(kept.exists())


class TheMouse(unittest.TestCase):
    """It goes where the last picture showed the control."""

    def test_a_control_is_reached_where_it_was_seen(self):
        run = usage_review.Run(Path("/nowhere"))
        run.state = {"controls": [{"id": "e", "at": [30, 40]}]}
        self.assertEqual(usage_review.point(run, ["1"]), {"origin": "viewport", "x": 30, "y": 40})
        self.assertEqual(usage_review.point(run, ["5", "6"])["x"], 5)
        with self.assertRaisesRegex(usage_review.Refused, "no control 2"):
            usage_review.point(run, ["2"])


class TheFilePicked(unittest.TestCase):
    """No tool drives the system's file dialog: the tester's file is what it answers."""

    def test_the_file_is_copied_in_the_runs_home_and_given_to_its_dialogs(self):
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "home").mkdir()
            run = usage_review.Run(Path(folder))
            run.state = {"runtime": folder, "session": "s"}
            file = Path(folder) / "statement.pdf"
            file.write_text("%PDF", encoding="utf-8")
            with mock.patch.object(run, "run_script") as told:
                usage_review.pick(run, file)
            given = f"{folder}/home/statement.pdf"
            self.assertEqual(told.call_args.args[1]["pickPdfFilePath"], given)
            self.assertEqual(Path(given).read_text(encoding="utf-8"), "%PDF")

    def test_a_file_that_no_dialog_takes_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            run = usage_review.Run(Path(folder))
            with self.assertRaisesRegex(usage_review.Refused, "no such file"):
                usage_review.pick(run, Path(folder) / "absent.pdf")
            (Path(folder) / "notes.txt").touch()
            with self.assertRaisesRegex(usage_review.Refused, "no dialog"):
                usage_review.pick(run, Path(folder) / "notes.txt")

    def test_each_dialog_named_exists_in_the_window(self):
        declared = (usage_review.ROOT / "src/lib/e2e.ts").read_text(encoding="utf-8")
        for dialogs in usage_review.DIALOGS.values():
            for dialog in dialogs:
                self.assertIn(f"{dialog}?:", declared)


class TheReport(unittest.TestCase):
    """A review that is not whole never reads as "nothing found"."""

    def problems(self, report: str) -> list[str]:
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "first").mkdir()
            (Path(folder) / "first/002.png").touch()
            return usage_review.report_problems(report, TITLES, Path(folder))

    def test_a_whole_report_has_no_problem(self):
        self.assertEqual(self.problems(REPORT), [])

    def test_what_is_missing_is_named(self):
        cases = {
            "journey missing: A fund pays": ("## A fund pays", "## Another"),
            "journey without its": ("Finished: yes", "It went well"),
            "journey not finished, with no reason": (" — the statement was refused", ""),
            "section missing or empty: Not covered": ("- The Windows build.", ""),
            "section missing or empty: Cost": ("2 runs, 6 minutes, 90,000 tokens.", ""),
            "more than five leads": ("- procedures: the filter", "- a\n" * 5 + "- procedures: the filter"),
            "finding without a picture": (" (first/002.png)", ""),
            "no such picture: first/003.png": ("002.png", "003.png"),
        }
        for problem, (there, instead) in cases.items():
            with self.subTest(problem):
                found = self.problems(REPORT.replace(there, instead))
                self.assertEqual(len(found), 1, found)
                self.assertIn(problem, found[0])

    def test_the_journeys_are_read_from_their_document_and_their_files_exist(self):
        text = usage_review.JOURNEYS.read_text(encoding="utf-8")
        self.assertEqual(len(usage_review.titles(text)), 4)
        files = re.findall(r"`(src-tauri/[^`]+)`", text)
        self.assertEqual(len(files), 3)
        for file in files:
            self.assertTrue((usage_review.ROOT / file).is_file(), file)


if __name__ == "__main__":
    unittest.main()
