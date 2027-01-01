"""Tests on the GitHub workflows' text — run with `just test-scripts`."""

import json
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


class CodecGate(unittest.TestCase):
    def test_ifc_042_the_drift_is_checked_after_the_regeneration_and_before_the_tests(self):
        text = (WORKFLOWS / "codec-gate.yml").read_text(encoding="utf-8")
        steps = [f"--bin generate_fixtures -- {surface}\n" for surface in ("excel", "fund-pdf", "bank-pdf")]
        steps += ["run: bash scripts/fixture-drift.sh\n", "run: cargo test --features dev-fixtures"]
        for step in steps:
            self.assertIn(step, text)
        places = [text.index(step) for step in steps]
        self.assertEqual(places, sorted(places))

    def test_1040_both_events_watch_the_same_files_the_toolchain_included(self):
        text = (WORKFLOWS / "codec-gate.yml").read_text(encoding="utf-8")
        lists = [re.findall(r'- "(.+)"', block) for block in re.findall(r'paths:\n((?:\s+- ".+"\n)+)', text)]
        self.assertEqual(len(lists), 2)
        self.assertEqual(lists[0], lists[1])
        self.assertIn("src-tauri/rust-toolchain.toml", lists[0])


class Tokens(unittest.TestCase):
    def test_1040_no_checkout_keeps_its_token(self):
        """A job runs the pull request's own scripts: the token must not be on its disk."""
        checkouts = [
            (workflow.name, step)
            for workflow in WORKFLOWS.glob("*.yml")
            for step in re.split(r"(?m)^\s*- (?=\w+:)", workflow.read_text(encoding="utf-8"))
            if "actions/checkout@" in step
        ]
        self.assertTrue(checkouts)
        self.assertEqual([name for name, step in checkouts if "persist-credentials: false" not in step], [])


class DaneelPins(unittest.TestCase):
    REVIEW = (WORKFLOWS / "review.yml").read_text(encoding="utf-8")

    def test_872_the_daneel_actions_share_one_release_the_plugins_one(self):
        """The reviewers, the checks and the agent's own plugins read the same rules."""
        pins = re.findall(r"uses: phileggel/daneel/plugins/app/actions/(\w+)@([0-9a-f]{40})  # (\S+)", self.REVIEW)
        self.assertEqual({action for action, _, _ in pins}, {"lanes", "review", "checks"})
        self.assertEqual(len({commit for _, commit, _ in pins}), 1)
        settings = json.loads((WORKFLOWS.parents[1] / ".claude" / "settings.json").read_text(encoding="utf-8"))
        self.assertEqual({tag for _, _, tag in pins}, {settings["extraKnownMarketplaces"]["daneel"]["source"]["ref"]})

    def test_872_the_common_rules_are_a_required_check(self):
        required = json.loads((WORKFLOWS.parents[1] / "required-checks.json").read_text(encoding="utf-8"))["checks"]
        self.assertIn("Common rules", required)
        self.assertRegex(self.REVIEW, r"(?m)^  checks:\n    name: Common rules$")


class Screens(unittest.TestCase):
    def test_842_the_screens_are_compared_after_the_e2e_and_required(self):
        required = json.loads((WORKFLOWS.parents[1] / "required-checks.json").read_text(encoding="utf-8"))["checks"]
        self.assertIn("screens / Screens", required)
        quality = (WORKFLOWS / "quality.yml").read_text(encoding="utf-8")
        # A manual run's skipped check would hide a red one.
        self.assertIn("if: github.event_name == 'pull_request' &&", quality.split("\n  screens:\n")[1])
        self.assertRegex(quality, r"(?m)^  screens:\n    needs: quality\n(?:    .*\n)*?    uses: phileggel/tauri-ci/\.github/workflows/screens\.yml@")

    def test_1268_every_shared_workflow_is_pinned_to_one_release(self):
        pins = {
            pin
            for workflow in WORKFLOWS.glob("*.yml")
            for pin in re.findall(r"uses: phileggel/tauri-ci/\S+@(\S+)(?:\s*#\s*(\S+))?", workflow.read_text(encoding="utf-8"))
        }
        self.assertEqual(len(pins), 1, pins)
        self.assertRegex(" ".join(pins.pop()), r"^[0-9a-f]{40} v\d+\.\d+\.\d+$")


class RunnerImages(unittest.TestCase):
    def test_572_every_job_runs_on_the_image_of_the_shared_checks(self):
        """tauri-ci's Linux jobs run on this image: a check on another, or on `latest`,
        would see other tools than the ones beside it (#572)."""
        images = {
            (workflow.name, image)
            for workflow in WORKFLOWS.glob("*.yml")
            for image in re.findall(r"(?m)^\s*runs-on:\s*(\S+)", workflow.read_text(encoding="utf-8"))
        }
        self.assertTrue(images, "no job names its image")
        self.assertEqual({(name, image) for name, image in images if image != "ubuntu-24.04"}, set())


if __name__ == "__main__":
    unittest.main()
