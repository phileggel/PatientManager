import type { BankStatementLine, BankStatementProcedureCandidate } from "@/bindings";

/** What the « Rapprocher » modal shows of a line's candidates; display only (#428). */

/** The two settlement-item kinds a selection can carry (BAS-113 — never mixed). */
export type SelectionKind = "groups" | "procedures";

/**
 * BAS-091/113 — Σ(selected settlement-item amounts): group totals for the
 * group scope, procedure billed amounts for the procedure scope. A guide while the
 * user ticks: the backend computes and judges the assignment again (BAS-094).
 */
export function coveredAmount(
  line: BankStatementLine,
  selected: string[],
  kind: SelectionKind = "groups",
): number {
  if (kind === "procedures") {
    return line.candidate_procedures
      .filter((c) => selected.includes(c.procedure_id))
      .reduce((sum, c) => sum + c.billed_amount, 0);
  }
  return line.candidate_groups
    .filter((c) => selected.includes(c.group_id))
    .reduce((sum, c) => sum + c.total_amount, 0);
}

const DAY_MS = 24 * 60 * 60 * 1000;

/**
 * Display-window filter over the (not date-bounded, BAS-112) open
 * procedure pool: keeps candidates whose `procedure_date` is within
 * `windowDays` before `now` (boundary inclusive). A procedure already
 * assigned to the line always passes (as BAS-068's recomposition rule
 * — hiding it would silently drop it on the next submit). Wire order is
 * preserved. `now` is injected for determinism.
 */
export function filterProceduresByWindow(
  candidates: BankStatementProcedureCandidate[],
  windowDays: number,
  now: Date,
  assignedProcedureIds: string[],
): BankStatementProcedureCandidate[] {
  const cutoff = new Date(now.getTime() - windowDays * DAY_MS);
  return candidates.filter(
    (candidate) =>
      assignedProcedureIds.includes(candidate.procedure_id) ||
      new Date(`${candidate.procedure_date}T00:00:00.000Z`).getTime() >= cutoff.getTime(),
  );
}
