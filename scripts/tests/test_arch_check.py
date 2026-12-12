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


class Source(unittest.TestCase):
    def test_a_comment_does_not_count_and_a_url_in_a_string_is_none(self):
        self.assertEqual(arch.without_comments('  // vi.mock("@/ui/components")'), "")
        self.assertEqual(arch.without_comments('x = "https://example.org"; // note'), 'x = "https://example.org"; ')
        self.assertEqual(arch.mocked_ui_components('// vi.mock("@/ui/components");\n\nvi.mock("@/ui/components");\n'), [3])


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


class ScreenTestsRenderTheRealUi(unittest.TestCase):
    """A10 (#820): a test mocks the gateway and the snackbar store, never a rendered `ui/` component (#807, #808)."""

    def test_820_a10_a_mocked_ui_component_is_found_on_its_line(self):
        source = 'import { x } from "y";\nvi.mock("@/ui/components", () => ({ Dialog: () => null }));\n'
        self.assertEqual(arch.mocked_ui_components(source), [2])
        self.assertEqual(arch.mocked_ui_components('vi.mock("@/ui/components/field/ComboboxField", () => ({}));\n'), [1])

    def test_874_a10_a_mocked_ui_folder_is_found(self):
        """Why A10 stays here: daneel's check reads the component's name, and this path has none."""
        self.assertEqual(arch.mocked_ui_components('vi.mock("@/ui/components/button", () => ({}));\n'), [1])

    def test_820_a10_the_snackbar_store_and_a_gateway_may_be_mocked(self):
        allowed = 'vi.mock("@/ui/components/snackbar", () => ({ toastService: { show: vi.fn() } }));\nvi.mock("../gateway");\n'
        self.assertEqual(arch.mocked_ui_components(allowed), [])

    def test_820_a10_the_scan_names_the_test_and_line(self):
        with tempfile.TemporaryDirectory() as root:
            features = Path(root) / "src" / "features"
            path = features / "fund" / "fund_list" / "FundList.test.tsx"
            path.parent.mkdir(parents=True)
            path.write_text('vi.mock("@/ui/components", async () => ({}));\n', encoding="utf-8")
            (features / "fund" / "fund_list" / "FundList.tsx").write_text('vi.mock("@/ui/components");\n', encoding="utf-8")
            with unittest.mock.patch.object(arch, "ROOT", Path(root)), unittest.mock.patch.object(arch, "FRONTEND", Path(root) / "src"):
                hits = arch.a10_tests_render_the_real_ui()
        self.assertEqual(len(hits), 1)
        self.assertIn("A10 src/features/fund/fund_list/FundList.test.tsx:1", hits[0])


if __name__ == "__main__":
    unittest.main()
