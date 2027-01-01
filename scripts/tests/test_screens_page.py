"""The page that shows the owner the screens a pull request moved (#842)."""

import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "screens-page.py"
sys.path.insert(0, str(SCRIPT.parent))
spec = importlib.util.spec_from_file_location("screens_page", SCRIPT)
page = importlib.util.module_from_spec(spec)
sys.modules["screens_page"] = page  # its dataclass looks its module up
spec.loader.exec_module(page)

COMMENT = """<!-- tauri-ci:screens -->
### Screens

3 captured, 1 beyond 0.3 %, compared with [run 111](https://github.com/o/r/actions/runs/111) of 2026-12-22T10:00:00Z.

The runner image changed since the baseline: linux: 1 → 2. Every screen may move with it.

| Platform | Screen | Differing | |
|---|---|---|---|
| linux | `screens/funds.png` | 1.250 % | **differs, not announced** |
| linux | `screens/patients.png` | 0.010 % | |
| linux | `screens/new.png` | | new |

The screens are in the `e2e-output-*` artifacts of [this run](https://github.com/o/r/actions/runs/222).
"""
MOVED = "| linux | `screens/funds.png` | 1.250 % | **differs, not announced** |"
LOST = "| linux | `screens/funds.png` |  | **no longer captured, not announced** |"


class ReadsTheComment(unittest.TestCase):
    def test_842_only_the_screens_beyond_the_threshold_are_kept(self):
        found = page.read_comment(COMMENT)
        self.assertEqual((found.before, found.after), ("111", "222"))
        self.assertEqual(found.screens, [("linux", "screens/funds.png", "1.250 %")])
        self.assertIn("runner image changed", found.image_note)

    def test_1268_an_announced_difference_is_kept_too(self):
        found = page.read_comment(COMMENT.replace("**differs, not announced**", "differs, announced"))
        self.assertEqual(len(found.screens), 1)

    def test_1268_a_screen_no_longer_captured_is_kept(self):
        found = page.read_comment(COMMENT.replace(MOVED, LOST))
        self.assertEqual(found.screens, [("linux", "screens/funds.png", "")])

    def test_842_a_comment_with_no_baseline_is_refused(self):
        with self.assertRaises(page.Refused):
            page.read_comment(COMMENT.replace("[run 111](https://github.com/o/r/actions/runs/111)", "no green run"))


class WritesThePage(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        for side in ("before", "after"):
            shot = self.root / side / "e2e-output-linux" / "screens" / "funds.png"
            shot.parent.mkdir(parents=True)
            shot.write_bytes(side.encode())

    def test_842_each_screen_shows_main_the_pull_request_and_the_difference(self):
        html = page.render("952", page.read_comment(COMMENT), self.root)
        self.assertEqual(html.count("<section"), 1)
        self.assertEqual(html.count(page.data_uri(b"before")), 2)
        self.assertEqual(html.count(page.data_uri(b"after")), 2)
        self.assertNotIn("patients", html)

    def test_1268_a_screen_no_longer_captured_shows_main_alone(self):
        (self.root / "after/e2e-output-linux/screens/funds.png").unlink()
        html = page.render("952", page.read_comment(COMMENT.replace(MOVED, LOST)), self.root)
        self.assertEqual(html.count(page.data_uri(b"before")), 1)
        self.assertIn("no longer captured", html)

    def test_842_a_missing_capture_is_refused_not_shown_empty(self):
        (self.root / "before/e2e-output-linux/screens/funds.png").unlink()
        with self.assertRaises(page.Refused):
            page.render("952", page.read_comment(COMMENT), self.root)


if __name__ == "__main__":
    unittest.main()
