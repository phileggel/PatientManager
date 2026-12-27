import { useState } from "react";
import type { BankStatementLine } from "@/bindings";
import { filterProceduresByWindow } from "../shared/selectionPresenter";

/** The search scopes of the « Rapprocher » modal: the line's fund only (BAS-090A). */
export type AssignScope = "fund" | "procedures";

/** BAS-068, BAS-111, BAS-113 — the candidates the window offers for a line, and those ticked. */
export function useCandidateChoice(
  line: BankStatementLine,
  procedureWindowDays: number | undefined,
  now: Date | undefined,
) {
  // A per-dialog override revealing procedures older than the window.
  const [showOlderProcedures, setShowOlderProcedures] = useState(false);
  const windowedProcedures =
    procedureWindowDays === undefined
      ? line.candidate_procedures
      : filterProceduresByWindow(
          line.candidate_procedures,
          procedureWindowDays,
          now ?? new Date(),
          line.assigned_procedure_ids,
        );
  const visibleProcedures = showOlderProcedures ? line.candidate_procedures : windowedProcedures;

  // The procedure scope exists only for a linked line.
  const canUseProcedures = line.fund_id !== null;
  // Default-scope rule: a line reopening with assigned procedures seeds the
  // procedure scope (takes precedence); otherwise the procedure scope opens
  // only when the fund-filtered group scope is empty and open procedures
  // exist (the no-bordereau case).
  const initialScope: AssignScope =
    canUseProcedures &&
    (line.assigned_procedure_ids.length > 0 ||
      (line.candidate_groups.length === 0 && line.candidate_procedures.length > 0))
      ? "procedures"
      : "fund";

  const [scope, setScope] = useState<AssignScope>(initialScope);
  // Split selections (BAS-113) — seeded with the current assignment so
  // submitting recomposes (replaces) the set rather than silently dropping it
  // (BAS-068); only the initial scope's selection is seeded.
  const [selectedGroupIds, setSelectedGroupIds] = useState<string[]>(
    initialScope === "procedures" ? [] : line.assigned_group_ids,
  );
  const [selectedProcedureIds, setSelectedProcedureIds] = useState<string[]>(
    initialScope === "procedures" ? line.assigned_procedure_ids : [],
  );

  // Switching scope always clears the visible selection; it never
  // silently spans scopes (and is not re-seeded when switching back).
  const switchScope = (next: AssignScope) => {
    if (next === scope) return;
    setScope(next);
    setSelectedGroupIds([]);
    setSelectedProcedureIds([]);
  };

  const toggleGroup = (groupId: string) => {
    setSelectedGroupIds((prev) =>
      prev.includes(groupId) ? prev.filter((id) => id !== groupId) : [...prev, groupId],
    );
  };
  const toggleProcedure = (procedureId: string) => {
    setSelectedProcedureIds((prev) =>
      prev.includes(procedureId) ? prev.filter((id) => id !== procedureId) : [...prev, procedureId],
    );
  };

  return {
    canUseProcedures,
    scope,
    switchScope,
    visibleProcedures,
    showOlderProcedures,
    revealOlderProcedures: () => setShowOlderProcedures(true),
    selected: scope === "procedures" ? selectedProcedureIds : selectedGroupIds,
    selectedGroupIds,
    selectedProcedureIds,
    toggleGroup,
    toggleProcedure,
  };
}
