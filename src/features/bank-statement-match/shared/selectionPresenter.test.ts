/**
 * Unit tests for selectionPresenter.ts — the total of a selection (BAS-091/113)
 * and the display window over the open procedures. `now` is injected.
 */
import { describe, expect, it } from "vitest";
import type { BankStatementLine, BankStatementProcedureCandidate } from "@/bindings";
import { coveredAmount, filterProceduresByWindow } from "./selectionPresenter";

function makeLine(overrides: Partial<BankStatementLine> = {}): BankStatementLine {
  return {
    line_id: "line-1",
    credit_line: { date: "2026-04-10", label: "CPAM75", amount: 150000 },
    status: "NeedsGroup",
    fund_id: "fund-1",
    assigned_group_ids: [],
    assigned_procedure_ids: [],
    covered_amount: 0,
    remainder_acknowledged: false,
    candidate_groups: [
      {
        group_id: "group-1",
        fund_id: "fund-1",
        fund_name: "CPAM Paris",
        payment_date: "2026-04-08",
        total_amount: 100000,
        is_exact_amount: false,
      },
    ],
    candidate_procedures: [
      {
        procedure_id: "proc-1",
        patient_name: "Jean Dupont",
        procedure_date: "2026-03-01",
        billed_amount: 60000,
        is_exact_amount: false,
      },
      {
        procedure_id: "proc-2",
        patient_name: "Marie Curie",
        procedure_date: "2026-03-05",
        billed_amount: 90000,
        is_exact_amount: false,
      },
    ],
    suggested_fund_id: null,
    suggested_fund_name: null,
    ...overrides,
  };
}

describe("coveredAmount — groups (pre-existing BAS-091 behavior)", () => {
  it("sums total_amount for selected group ids (groups is the default kind)", () => {
    const line = makeLine();
    expect(coveredAmount(line, ["group-1"])).toBe(100000);
  });

  it("returns 0 for an empty selection", () => {
    const line = makeLine();
    expect(coveredAmount(line, [])).toBe(0);
  });
});

describe("coveredAmount — procedures (BAS-113 settlement-item-aware)", () => {
  it("sums billed_amount for selected procedure ids when the procedure scope is active", () => {
    const line = makeLine();
    expect(coveredAmount(line, ["proc-1", "proc-2"], "procedures")).toBe(150000);
  });

  it("sums only the selected procedure ids, ignoring unselected candidates", () => {
    const line = makeLine();
    expect(coveredAmount(line, ["proc-1"], "procedures")).toBe(60000);
  });

  it("returns 0 for an empty procedure selection", () => {
    const line = makeLine();
    expect(coveredAmount(line, [], "procedures")).toBe(0);
  });

  it("never mixes group and procedure amounts across kinds", () => {
    const line = makeLine();
    // A procedure id happens to be selected while kind="groups" — must not
    // accidentally match against candidate_procedures.
    expect(coveredAmount(line, ["proc-1"])).toBe(0);
  });
});

const NOW = new Date("2026-05-01T00:00:00.000Z");

function makeCandidate(
  overrides: Partial<BankStatementProcedureCandidate> = {},
): BankStatementProcedureCandidate {
  return {
    procedure_id: "proc-1",
    patient_name: "Jean Dupont",
    procedure_date: "2026-04-01",
    billed_amount: 50000,
    is_exact_amount: false,
    ...overrides,
  };
}

describe("filterProceduresByWindow", () => {
  it("keeps a procedure dated within the window (recent)", () => {
    const candidate = makeCandidate({ procedure_id: "proc-recent", procedure_date: "2026-04-20" });
    const result = filterProceduresByWindow([candidate], 90, NOW, []);
    expect(result.map((c) => c.procedure_id)).toEqual(["proc-recent"]);
  });

  it("excludes a procedure dated before the window (90 days before 2026-05-01)", () => {
    // 2026-05-01 minus 90 days = 2026-01-31; 2026-01-15 is outside the window.
    const candidate = makeCandidate({ procedure_id: "proc-old", procedure_date: "2026-01-15" });
    const result = filterProceduresByWindow([candidate], 90, NOW, []);
    expect(result).toEqual([]);
  });

  it("keeps a procedure dated exactly at the window boundary (inclusive)", () => {
    // 2026-05-01 minus 90 days = 2026-01-31.
    const candidate = makeCandidate({
      procedure_id: "proc-boundary",
      procedure_date: "2026-01-31",
    });
    const result = filterProceduresByWindow([candidate], 90, NOW, []);
    expect(result.map((c) => c.procedure_id)).toEqual(["proc-boundary"]);
  });

  it("respects a custom window size (7 days)", () => {
    const withinSeven = makeCandidate({
      procedure_id: "proc-within-7",
      procedure_date: "2026-04-26",
    });
    const beyondSeven = makeCandidate({
      procedure_id: "proc-beyond-7",
      procedure_date: "2026-04-20",
    });
    const result = filterProceduresByWindow([withinSeven, beyondSeven], 7, NOW, []);
    expect(result.map((c) => c.procedure_id)).toEqual(["proc-within-7"]);
  });

  it("always keeps a procedure already assigned to the line, regardless of its date", () => {
    const assignedButOld = makeCandidate({
      procedure_id: "proc-assigned-old",
      procedure_date: "2025-01-01",
    });
    const result = filterProceduresByWindow([assignedButOld], 90, NOW, ["proc-assigned-old"]);
    expect(result.map((c) => c.procedure_id)).toEqual(["proc-assigned-old"]);
  });

  it("preserves wire order among the candidates that pass the filter", () => {
    const a = makeCandidate({ procedure_id: "proc-a", procedure_date: "2026-04-10" });
    const b = makeCandidate({ procedure_id: "proc-b", procedure_date: "2026-04-20" });
    const result = filterProceduresByWindow([a, b], 90, NOW, []);
    expect(result.map((c) => c.procedure_id)).toEqual(["proc-a", "proc-b"]);
  });
});
