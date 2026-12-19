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
  const [answer, setAnswer] = useState<{ key: string; total: number | null } | null>(null);
  // One string, so a new array of the same ids reads nothing again.
  const key = ids.length === 0 ? "" : `${kind}\n${ids.join("\n")}`;

  useEffect(() => {
    if (!key) return;
    const [selectionKind, ...selected] = key.split("\n");
    let current = true;
    const read = selectionKind === "groups" ? getFundGroupsTotal : getProceduresTotal;
    read(selected).then((result) => {
      if (!current) return;
      if (result.success) {
        setAnswer({ key, total: result.data });
      } else {
        logger.error("[useSelectionTotal] total failed", { code: result.error.code });
        setAnswer({ key, total: null });
      }
    });
    return () => {
      current = false;
    };
  }, [key]);

  if (!key) return 0;
  return answer?.key === key ? answer.total : (answer?.total ?? null);
}
