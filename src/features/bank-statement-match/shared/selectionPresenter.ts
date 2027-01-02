import type { BankStatementProcedureCandidate } from "@/bindings";
import { oldestDayOfWindow } from "@/ui/format/formatters";

/** What the « Rapprocher » modal shows of a line's candidates; display only (#428). */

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
  const oldestDay = oldestDayOfWindow(windowDays, now);
  return candidates.filter(
    (candidate) =>
      assignedProcedureIds.includes(candidate.procedure_id) ||
      candidate.procedure_date >= oldestDay,
  );
}
