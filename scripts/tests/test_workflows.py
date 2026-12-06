"""Tests on the GitHub workflows' text — run with `just test-scripts`."""

import re
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github" / "workflows"

# `closed` in a `types:` list, inline (`[opened, closed]`) or as block items (`- closed`).
LISTENS_TO_CLOSED = re.compile(r"types:\s*(\[[^\]]*\bclosed\b|\n(\s*-\s*\w+\s*\n)*\s*-\s*closed\b)")
# The group's key starts with the pull request number, the ref only as its fallback.
KEYED_ON_THE_PULL_REQUEST = re.compile(r"^\s*group:\s*[\w-]*\$\{\{\s*github\.event\.pull_request\.number\s*\|\|", re.MULTILINE)


class ClosedRuns(unittest.TestCase):
    def test_flow_086_a_closed_run_joins_only_its_pull_request_s_group(self):
        """A merged pull request's `closed` run carries the base branch as `github.ref`;
        a group keyed on the ref would cancel `main`'s push runs (FLOW-086)."""
        listening = []
        for workflow in sorted(WORKFLOWS.glob("*.yml")):
            text = workflow.read_text(encoding="utf-8")
            if not LISTENS_TO_CLOSED.search(text):
                continue
            listening.append(workflow.name)
            self.assertRegex(text, KEYED_ON_THE_PULL_REQUEST, workflow.name)
        self.assertTrue(listening, "no workflow listens to closed")

    def test_flow_086_the_patterns_catch_both_list_forms_and_a_wrong_key(self):
        self.assertTrue(LISTENS_TO_CLOSED.search("types: [opened, closed]"))
        self.assertTrue(LISTENS_TO_CLOSED.search("types:\n      - opened\n      - closed\n"))
        self.assertFalse(LISTENS_TO_CLOSED.search("types: [opened, synchronize]"))
        self.assertTrue(KEYED_ON_THE_PULL_REQUEST.search("  group: q-${{ github.event.pull_request.number || github.ref }}"))
        self.assertFalse(KEYED_ON_THE_PULL_REQUEST.search("  group: q-${{ github.ref }}-${{ github.event.pull_request.number }}"))


# A checkout step whose `ref` is the pull request's base commit.
CHECKS_OUT_THE_BASE = re.compile(
    r"uses:\s*actions/checkout@\S+.*\n(\s+#.*\n)*\s+with:\s*\n(\s+\w[\w-]*:.*\n)*?\s+ref:\s*\$\{\{\s*github\.event\.pull_request\.base\.sha\s*\}\}"
)


class DescriptionCheck(unittest.TestCase):
    def test_806_the_description_is_judged_by_the_base_branch_s_privacy_check(self):
        """A pull request that edits `privacy-check.py` must not be judged by its own edit:
        the workflow checks out the base commit before it runs the check (#806)."""
        text = (WORKFLOWS / "pr-description.yml").read_text(encoding="utf-8")
        self.assertRegex(text, CHECKS_OUT_THE_BASE)
        self.assertIn("github.event.pull_request.body", text)

    def test_806_the_pattern_tells_the_base_from_the_merge_commit(self):
        base = (
            "      - uses: actions/checkout@abc  # v7\n"
            "        with:\n"
            "          persist-credentials: false\n"
            "          ref: ${{ github.event.pull_request.base.sha }}\n"
        )
        self.assertRegex(base, CHECKS_OUT_THE_BASE)
        self.assertNotRegex("      - uses: actions/checkout@abc  # v7\n      - name: x\n", CHECKS_OUT_THE_BASE)
        self.assertNotRegex(
            "      - uses: actions/checkout@abc\n        with:\n          ref: ${{ github.event.pull_request.head.sha }}\n",
            CHECKS_OUT_THE_BASE,
        )


if __name__ == "__main__":
    unittest.main()
