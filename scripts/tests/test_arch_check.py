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


class TypedWireErrors(unittest.TestCase):
    def test_a_string_error_is_found_and_a_typed_one_is_not(self):
        self.assertTrue(arch.returns_string_error("pub async fn f() -> Result<Vec<Fund>, String> {"))
        self.assertFalse(arch.returns_string_error("pub async fn f() -> Result<Vec<Fund>, FundError> {"))
        self.assertFalse(arch.returns_string_error("pub async fn f() -> Result<HashMap<String, u32>, FundError> {"))


class Ratchet(unittest.TestCase):
    def test_a_count_above_the_record_fails(self):
        hits = arch.ratchet_counts("A6", "id-less tags", {"a.tsx": 3}, {"a.tsx": 2})
        self.assertEqual(len(hits), 1)
        self.assertIn("allowlist records 2", hits[0])

    def test_a_count_below_the_record_asks_for_a_rewrite(self):
        hits = arch.ratchet_counts("A6", "id-less tags", {"a.tsx": 1}, {"a.tsx": 2})
        self.assertIn("run --write-allowlist", hits[0])

    def test_a_new_file_with_debt_fails_and_a_cleaned_file_asks_for_a_rewrite(self):
        self.assertEqual(len(arch.ratchet_counts("A7", "texts", {"new.tsx": 1}, {})), 1)
        self.assertIn("no texts left", arch.ratchet_counts("A7", "texts", {}, {"old.tsx": 1})[0])

    def test_the_recorded_state_passes(self):
        self.assertEqual(arch.ratchet_counts("A1", "calls", {"a.ts": 2}, {"a.ts": 2}), [])

    def test_a_new_cross_feature_import_fails(self):
        pair = {"from": "src/features/a/x.ts", "to": "@/features/b/y"}
        self.assertEqual(len(arch.ratchet_pairs([pair], [])), 1)
        self.assertEqual(arch.ratchet_pairs([pair], [pair]), [])


class Source(unittest.TestCase):
    def test_comments_and_strings_do_not_count(self):
        self.assertEqual(arch.without_comments("  // commands.getFunds()"), "")
        self.assertNotIn("commands.", arch.without_strings('log("commands.getFunds")'))

    def test_code_only_blanks_comments_and_keeps_lines_and_strings(self):
        src = 'import { a } from "@/features/x/y";\n// import { b } from "@/features/z/w";\n'
        self.assertEqual(arch.IMPORT.findall(arch.code_only(src)), ["@/features/x/y"])
        self.assertEqual(arch.code_only("a\n// b\nc").count("\n"), 2)

    def test_a_url_in_a_string_is_not_a_comment(self):
        tag = '<Button title="See https://example.org" id="fund-list-add" />'
        self.assertEqual(arch.without_comments(tag), tag)
        self.assertEqual(arch.without_comments('x = "a//b"; // note'), 'x = "a//b"; ')
        tags = list(arch.opening_tags(arch.code_only(tag), arch.INTERACTIVE_COMPONENTS))
        self.assertIn('id="fund-list-add"', tags[0][2])

    def test_a_commented_out_cross_context_import_is_not_a_violation(self):
        with tempfile.TemporaryDirectory() as root:
            contexts = Path(root) / "src-tauri" / "src" / "context"
            (contexts / "fund").mkdir(parents=True)
            (contexts / "fund" / "domain.rs").write_text(
                "// use crate::context::bank::domain;\nuse crate::context::bank::api;\n", encoding="utf-8"
            )
            with unittest.mock.patch.object(arch, "ROOT", Path(root)), unittest.mock.patch.object(arch, "CONTEXTS", contexts):
                hits = arch.a3_cross_context()
        self.assertEqual(len(hits), 1)
        self.assertIn("domain.rs:2", hits[0])

    def test_a_cfg_test_module_is_not_production(self):
        rust = "use crate::context::fund;\n#[cfg(test)]\nmod tests {\n    use crate::context::bank;\n}\n"
        self.assertEqual([n for n, _ in arch.production_lines(rust)], [1])

    def test_872_a_sibling_test_file_is_not_production(self):
        """Unit tests sit in `<file>_tests.rs` (test-rules): A3, B18 and B24 skip them as they skip an inline module."""
        with tempfile.TemporaryDirectory() as root:
            (Path(root) / "fund").mkdir()
            for name in ("domain.rs", "domain_tests.rs", "latests.rs"):
                (Path(root) / "fund" / name).write_text("use crate::context::bank::api;\n", encoding="utf-8")
            self.assertEqual([path.name for path in arch.rust_sources(Path(root))], ["domain.rs", "latests.rs"])


class UseCases(unittest.TestCase):
    """B18 and B24 (FLOW-003): what only `reviewer-arch` used to catch."""

    def counts(self, rule, files):
        with tempfile.TemporaryDirectory() as root:
            use_cases = Path(root) / "src-tauri" / "src" / "use_cases"
            for name, source in files.items():
                path = use_cases / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(source, encoding="utf-8")
            with unittest.mock.patch.object(arch, "ROOT", Path(root)), unittest.mock.patch.object(arch, "USE_CASES", use_cases):
                return rule()

    def test_flow_003_b18_a_use_case_importing_another_is_counted(self):
        counts = self.counts(
            arch.b18_use_case_imports,
            {
                "excel_import/orchestrator.rs": (
                    "use crate::use_cases::excel_import::error::ExcelImportError;\n"
                    "use crate::use_cases::procedure_orchestration::ProcedureOrchestrationService;\n"
                    "// use crate::use_cases::overpayment::X;\n"
                    "#[cfg(test)]\nmod tests {\n    use crate::use_cases::overpayment::Fake;\n}\n"
                ),
                "overpayment/api.rs": "fn f(o: Arc<crate::use_cases::overpayment::OverpaymentOrchestrator>) {}\n",
            },
        )
        self.assertEqual(counts, {"src-tauri/src/use_cases/excel_import/orchestrator.rs": 1})

    def test_flow_003_b24_sqlx_in_a_use_case_is_counted_outside_its_unit_of_work(self):
        counts = self.counts(
            arch.b24_sqlx_in_use_cases,
            {
                "db_backup/orchestrator.rs": (
                    "/// the `sqlx` detail is logged\n"
                    'sqlx::query(sqlx::AssertSqlSafe(format!("VACUUM")))\n'
                    'let label = "sqlx::query";\n'
                    "#[cfg(test)]\nmod tests {\n    use sqlx::SqlitePool;\n}\n"
                ),
                "excel_import/amount_mapping_repo.rs": "use sqlx::SqlitePool;\nlet rows = sqlx::query!(\n",
                "bank_manual_match/sqlx_uow.rs": "tx: sqlx::Transaction<'static, sqlx::Sqlite>,\n",
                "bank_manual_match/mod.rs": "mod sqlx_uow;\n",
            },
        )
        self.assertEqual(
            counts,
            {
                "src-tauri/src/use_cases/db_backup/orchestrator.rs": 1,
                "src-tauri/src/use_cases/excel_import/amount_mapping_repo.rs": 2,
            },
        )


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
            state = {
                "commands_outside_gateways": {}, "cross_feature_imports": [], "missing_ids": {}, "literal_attributes": {},
                "use_case_imports": {}, "sqlx_in_use_cases": {}, "frontend_logic_files": ["src/features/fund/shared/rule.ts"],
            }
            # The rewrite prints "arch-allowlist.json rewritten": from a temporary tree, that line would read as the real file's.
            with unittest.mock.patch.object(arch, "ALLOWLIST", allowlist), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(arch.write_allowlist(state, {"frontend_logic_files": []}), 1)
                self.assertEqual(allowlist.read_text(encoding="utf-8"), "{}")
                self.assertEqual(arch.write_allowlist({**state, "frontend_logic_files": []}, {"frontend_logic_files": ["src/features/x.ts"]}), 0)


class SubmitNamesItsForm(unittest.TestCase):
    """A9 (#819): a submit button outside its `<form>` names it with `form=`, or a click submits nothing (#808)."""

    # #808's shape: the footer's submit is a Dialog action, rendered outside the form.
    DIALOG_808 = (
        "export function EditFundModal() {\n"
        "  return (\n"
        "    <Dialog\n"
        '      id="edit-fund-dialog"\n'
        "      actions={\n"
        '        <Button id="edit-fund-save" type="submit">\n'
        '          {t("save")}\n'
        "        </Button>\n"
        "      }\n"
        "    >\n"
        '      <form id="edit-fund-form" onSubmit={handleSubmit}>\n'
        '        <TextField id="fund-name" />\n'
        "      </form>\n"
        "    </Dialog>\n"
        "  );\n"
        "}\n"
    )

    def test_819_a9_the_808_shape_is_found_on_its_line(self):
        self.assertEqual(arch.submits_outside_form(self.DIALOG_808), [6])

    def test_819_a9_the_808_shape_with_form_passes(self):
        named = self.DIALOG_808.replace('type="submit">', 'type="submit" form="edit-fund-form">')
        self.assertEqual(arch.submits_outside_form(named), [])

    def test_819_a9_a_submit_inside_its_form_and_a_plain_button_pass(self):
        inside = '<form id="f" onSubmit={s}>\n  <TextField id="x" />\n  <Button id="ok" type="submit">Ok</Button>\n</form>\n'
        self.assertEqual(arch.submits_outside_form(inside), [])
        self.assertEqual(arch.submits_outside_form('<Button id="next" type="button" onClick={go}>Next</Button>\n'), [])

    def test_819_a9_a_submit_after_its_form_closes_is_found(self):
        after = '<form id="f">\n  <TextField id="x" />\n</form>\n<Button id="ok" type="submit">Ok</Button>\n'
        self.assertEqual(arch.submits_outside_form(after), [4])

    def test_819_a9_the_scan_names_the_file_and_line(self):
        with tempfile.TemporaryDirectory() as root:
            features = Path(root) / "src" / "features"
            path = features / "fund" / "edit_fund_modal" / "EditFundModal.tsx"
            path.parent.mkdir(parents=True)
            path.write_text(self.DIALOG_808, encoding="utf-8")
            with unittest.mock.patch.object(arch, "ROOT", Path(root)), unittest.mock.patch.object(arch, "FEATURES", features):
                hits = arch.a9_submit_names_its_form()
        self.assertEqual(len(hits), 1)
        self.assertIn("A9 src/features/fund/edit_fund_modal/EditFundModal.tsx:6", hits[0])


class ScreenTestsRenderTheRealUi(unittest.TestCase):
    """A10 (#820): a test mocks the gateway and the snackbar store, never a rendered `ui/` component (#807, #808)."""

    def test_820_a10_a_mocked_ui_component_is_found_on_its_line(self):
        source = 'import { x } from "y";\nvi.mock("@/ui/components", () => ({ Dialog: () => null }));\n'
        self.assertEqual(arch.mocked_ui_components(source), [2])
        self.assertEqual(arch.mocked_ui_components('vi.mock("@/ui/components/field/ComboboxField", () => ({}));\n'), [1])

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
