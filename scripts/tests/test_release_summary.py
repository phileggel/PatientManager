"""The summaries the update banner shows — run with `just test-scripts`.

`release-summary/<version>/fr.txt` and `en.txt`, committed before the version's tag: the
release puts both in `latest.json`, and the window shows the one of the user's language.
A paragraph is one line, and a blank line parts two: the window joins the lines of a
paragraph. The length keeps the whole text in sight in the smallest window (800 × 600).
"""

import re
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SUMMARIES = ROOT / "release-summary"
LANGUAGES = ["en.txt", "fr.txt"]
VERSION = re.compile(r"\d+\.\d+\.\d+")
MAX_CHARACTERS = 800
MAX_PARAGRAPHS = 6


def problems(summaries: Path) -> list[str]:
    found = []
    for folder in sorted(summaries.iterdir()) if summaries.exists() else []:
        if not VERSION.fullmatch(folder.name):
            found.append(f"{folder.name}: not a version")
            continue
        if sorted(file.name for file in folder.iterdir()) != LANGUAGES:
            found.append(f"{folder.name}: holds fr.txt and en.txt, nothing else")
            continue
        for file in LANGUAGES:
            text = (folder / file).read_text(encoding="utf-8").rstrip()
            name = f"{folder.name}/{file}"
            paragraphs = text.split("\n\n")
            if not text:
                found.append(f"{name}: blank")
            if any("\n" in paragraph or not paragraph.strip() for paragraph in paragraphs if text):
                found.append(f"{name}: a paragraph is one line, and one blank line parts two")
            if len(text) > MAX_CHARACTERS or len(paragraphs) > MAX_PARAGRAPHS:
                found.append(f"{name}: over {MAX_CHARACTERS} characters or {MAX_PARAGRAPHS} paragraphs")
    return found


class ReleaseSummary(unittest.TestCase):
    def found(self, files: dict[str, str]) -> list[str]:
        with tempfile.TemporaryDirectory() as folder:
            for name, text in files.items():
                path = Path(folder) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            return problems(Path(folder))

    def test_1140_the_summaries_of_this_repository_are_shown_as_they_are_written(self):
        self.assertEqual(problems(SUMMARIES), [])

    def test_1140_paragraphs_on_one_line_each_pass(self):
        self.assertEqual(self.found({"1.0.0/fr.txt": "Un.\n\nDeux.\n", "1.0.0/en.txt": "One.\n\nTwo.\n"}), [])

    def test_1140_what_the_window_would_not_show_as_written_is_named(self):
        for text in ("One\nline.", "One.\n\n\nTwo.", "\n\nOne.", " \n", "x" * 801, "\n\n".join("abcdefg")):
            with self.subTest(text=text[:12]):
                self.assertEqual(len(self.found({"1.0.0/fr.txt": "Un.", "1.0.0/en.txt": text})), 1)

    def test_1140_a_missing_language_and_a_folder_that_is_no_version_are_named(self):
        self.assertEqual(len(self.found({"1.0.0/fr.txt": "Un.", "v1.0.1/fr.txt": "Un."})), 2)


if __name__ == "__main__":
    unittest.main()
