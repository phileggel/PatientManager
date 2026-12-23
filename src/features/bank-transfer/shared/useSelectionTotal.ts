import { useEffect, useState } from "react";
import { logger } from "@/infra/logger";
import { getFundGroupsTotal, getProceduresTotal } from "../gateway";

/** What a selection is made of: fund-payment groups, or procedures (BSM-072). */
export type SelectionKind = "groups" | "procedures";

/**
 * BSM-072 — the amount a selection would give its bank entry, as the backend
 * totals it: 0 for an empty selection, `null` while no total is known (none
 * answered yet, or the read failed). While a new answer is on its way, the
 * last one known stays; an answer for a selection no longer held is dropped.
 */
export function useSelectionTotal(kind: SelectionKind, ids: string[]): number | null {
  const [total, setTotal] = useState<number | null>(null);
  // The selection last read: a new array of the same ids is not another one.
  const [held, setHeld] = useState({ kind, ids });
  if (held.kind !== kind || !sameIds(held.ids, ids)) setHeld({ kind, ids });

  useEffect(() => {
    if (held.ids.length === 0) return;
    let current = true;
    const read = held.kind === "groups" ? getFundGroupsTotal : getProceduresTotal;
    read(held.ids)
      .then((result) => {
        if (!current) return;
        if (result.success) {
          setTotal(result.data);
        } else {
          logger.error("[useSelectionTotal] total failed", { code: result.error.code });
          setTotal(null);
        }
      })
      .catch((error) => {
        logger.error("[useSelectionTotal] exception reading the total", { error });
        if (current) setTotal(null);
      });
    return () => {
      current = false;
    };
  }, [held]);

  return ids.length === 0 ? 0 : total;
}

function sameIds(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}
