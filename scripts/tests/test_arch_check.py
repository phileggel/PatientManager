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


class LogicInsideAFile(unittest.TestCase):
    """A8 (#1222): a sum or a list of statuses is caught in a file whose name is a display kind."""

    BINDINGS = 'export type ProcedureStatus = "CREATED" | /** Paid by the fund. */ "FUND_PAID" | "OVERPAID";\n'
    TOTAL = "export const total = (rows: Row[]) =>\n  rows.reduce((sum, row) => sum + row.amount, 0);\n"

    def hits(self, files, typed_totals=()):
        with tempfile.TemporaryDirectory() as root:
            src = Path(root) / "src"
            for name, text in {"bindings.ts": self.BINDINGS, **{f"features/{name}": text for name, text in files.items()}}.items():
                path = src / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            with unittest.mock.patch.multiple(
                arch,
                ROOT=Path(root),
                FEATURES=src / "features",
                BINDINGS=src / "bindings.ts",
                TYPED_TOTALS={f"src/features/{name}": "the amounts being typed" for name in typed_totals},
            ):
                return arch.a8_logic_inside_files()

    def test_1222_a_sum_is_caught_in_a_hook_a_presenter_a_types_file_and_a_component(self):
        loop = "let total = 0;\nfor (const row of rows) total += row.amount;\n"
        for name, text in [
            ("fund/useTotal.ts", self.TOTAL),
            ("fund/shared/presenter.ts", self.TOTAL),
            ("fund/model/fund.types.ts", self.TOTAL),
            ("fund/FundCard.tsx", self.TOTAL),
            ("fund/useLoop.ts", loop),
        ]:
            with self.subTest(name):
                hits = self.hits({name: text})
                self.assertEqual(len(hits), 1, hits)
                self.assertIn(f"src/features/{name}:2: a figure added up", hits[0])

    def test_1222_a_sum_is_caught_in_each_way_of_writing_it(self):
        for text in [
            "rows.reduce((s, r) => { const v = r.amount ?? 0; return s + v; }, 0);",
            "rows.reduce<Record<string, number>>((s, r) => ({ ...s, [r.id]: s[r.id] + r.amount }), {});",
            "for (const r of rows) total = total + r.amount;",
            "rows.reduce((acc, r) => { acc.total += r.amount; return acc; }, { total: 0 });",
            'const accept = "image/*"; total += r.amount; /* the images */',
        ]:
            with self.subTest(text):
                self.assertEqual(len(self.hits({"fund/useTotal.ts": text})), 1)

    def test_1222_a_list_of_statuses_is_caught_in_a_hook_a_presenter_and_a_types_file(self):
        as_set = '// PRO-330\nconst PAID = new Set<ProcedureStatus>([\n  "FUND_PAID",\n  "OVERPAID",\n]);\n'
        as_list = 'x();\nconst isPaid = ["FUND_PAID", "OVERPAID"].includes(status);\n'
        for name, text in [
            ("procedure/useRow.ts", as_set),
            ("procedure/shared/presenter.ts", as_list),
            ("procedure/model/row.types.ts", as_set),
        ]:
            with self.subTest(name):
                hits = self.hits({name: text})
                self.assertEqual(len(hits), 1, hits)
                self.assertIn(f"src/features/{name}:2: a list of statuses", hits[0])

    def test_1222_what_only_shows_is_let_through(self):
        shown = {
            "procedure/shared/presenter.ts": 'switch (s) {\n  case "FUND_PAID":\n  case "OVERPAID":\n    return "paid";\n}\n',
            "procedure/useCount.ts": "for (const row of rows) counts[row.kind] += 1;\n",
            "procedure/useNumber.ts": "const n = rows.reduce((count, row) => (row.paid ? count + 1 : count), 0);\n",
            "procedure/useKinds.ts": "rows.reduce((n, row) => { n[row.kind] += 1; seen++; return n; }, {});\n",
            "procedure/useLabel.ts": 'label += " (closed)";\n',
            "procedure/useFirst.ts": "const first = dates.reduce((a, b) => (a < b ? a : b));\n",
            "procedure/useSort.ts": 'const columns = ["name", "date"];\nconst one = ["CREATED"];\n',
            "procedure/useNote.ts": '// once: rows.reduce((sum, row) => sum + row.amount, 0) and ["FUND_PAID", "OVERPAID"]\n',
            "procedure/useRow.test.ts": self.TOTAL,
            "procedure/shared/__fixtures__/rows.ts": self.TOTAL,
        }
        self.assertEqual(self.hits(shown), [])

    def test_1222_a_total_being_typed_is_let_through_by_name_once(self):
        editor = "line/useSplitEditor.ts"
        self.assertEqual(self.hits({editor: self.TOTAL}, [editor]), [])
        self.assertEqual(len(self.hits({editor: self.TOTAL * 2}, [editor])), 1)
        gone = self.hits({editor: "export const x = 1;\n"}, [editor])
        self.assertEqual(len(gone), 1)
        self.assertIn("drop it from TYPED_TOTALS", gone[0])


if __name__ == "__main__":
    unittest.main()
