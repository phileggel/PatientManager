import { useCallback } from "react";
import type { LineCover } from "@/bindings";
import { useSelectionRead } from "@/infra/cache/useSelectionRead";
import { getBankLineCover } from "../gateway";
import type { AssignScope } from "./useCandidateChoice";

/**
 * BAS-091, BAS-094 — what the items ticked cover of the line, as the backend judges it.
 * `cover` is `null` while
 * unknown. `isCurrent` is false while the answer for the items ticked now is awaited: nothing is
 * decided on the one before.
 */
export function useSelectionCover(lineAmount: number, scope: AssignScope, selected: string[]) {
  const read = useCallback(
    (ids: string[]) =>
      getBankLineCover(
        lineAmount,
        scope === "procedures"
          ? { type: "Procedures", procedure_ids: ids }
          : { type: "Groups", group_ids: ids },
      ),
    [lineAmount, scope],
  );
  const { data, error, isCurrent } = useSelectionRead(selected, read);
  const nothing: LineCover = { covered_amount: 0, gap_amount: lineAmount, extent: "Nothing" };

  return selected.length === 0
    ? { cover: nothing, isCurrent: true, error: null }
    : { cover: data, isCurrent, error };
}
