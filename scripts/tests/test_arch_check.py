"""Tests for scripts/arch-check.py — run with `just test-scripts`."""

import contextlib
import importlib.util
import io
import tempfile
import unittest
import unittest.mock
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("arch_check", Path(__file__).resolve().parents[1] / "arch-check.py")
arch = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(arch)


class FrontendLogic(unittest.TestCase):
    """A8 (TODO-016): logic lives in Rust; the frontend logic files of today are frozen."""

    def files(self, *names):
        with tempfile.TemporaryDirectory() as root:
            features = Path(root) / "src" / "features"
            for name in names:
                path = features / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("export const x = 1;\n", encoding="utf-8")
            with unittest.mock.patch.object(arch, "ROOT", Path(root)), unittest.mock.patch.object(arch, "FEATURES", features):
                return arch.a8_frontend_logic_files()

    def test_todo_016_a_file_that_renders_holds_state_or_talks_to_the_backend_is_not_logic(self):
        display = [
            "patient/PatientPage.tsx",
            "patient/index.ts",
            "patient/gateway.ts",
            "patient/store.ts",
            "patient/shared/types.ts",
            "procedure/model/procedure-row.types.ts",
            "procedure/ui/ui.styles.ts",
            "patient/patient_list/usePatientList.ts",
            "patient/patient_list/useSortPatientList.ts",
            "patient/shared/presenter.ts",
            "db-backup/shared/errorPresenter.ts",
            "procedure/model/patient.presenter.ts",
            "shell/import_modal/lastFolderStore.ts",
            "patient/shared/validatePatient.test.ts",
            "fund-payment-match/shared/__fixtures__/reportFixtures.ts",
        ]
        self.assertEqual(self.files(*display), [])

    def test_todo_016_validators_rules_and_helpers_are_logic(self):
        logic = [
            "dashboard/utils/aggregation.ts",
            "patient/shared/validatePatient.ts",
            "procedure/model/overdue.logic.ts",
        ]
        self.assertEqual(self.files(*logic, "patient/gateway.ts"), [f"src/features/{name}" for name in logic])

    def test_todo_016_a_new_logic_file_fails_and_a_removed_one_asks_for_a_rewrite(self):
        recorded = ["src/features/patient/shared/validatePatient.ts"]
        new = arch.ratchet_files("A8", ["src/features/fund/shared/rule.ts", *recorded], recorded)
        self.assertEqual(len(new), 1)
        self.assertIn("src/features/fund/shared/rule.ts", new[0])
        self.assertIn("logic lives in Rust", new[0])
        gone = arch.ratchet_files("A8", [], recorded)
        self.assertIn("run --write-allowlist", gone[0])
        self.assertEqual(arch.ratchet_files("A8", recorded, recorded), [])

    def test_todo_016_the_allowlist_never_gains_a_logic_file(self):
        with tempfile.TemporaryDirectory() as root:
            allowlist = Path(root) / "arch-allowlist.json"
            allowlist.write_text("{}", encoding="utf-8")
            new = ["src/features/fund/shared/rule.ts"]
            # The rewrite prints "arch-allowlist.json rewritten": from a temporary tree, that line would read as the real file's.
            with unittest.mock.patch.object(arch, "ALLOWLIST", allowlist), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(arch.write_allowlist(new, []), 1)
                self.assertEqual(allowlist.read_text(encoding="utf-8"), "{}")
                self.assertEqual(arch.write_allowlist([], ["src/features/x.ts"]), 0)


if __name__ == "__main__":
    unittest.main()
