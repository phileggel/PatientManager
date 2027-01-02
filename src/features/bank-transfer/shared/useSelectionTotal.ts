import { useSelectionRead } from "@/infra/cache/useSelectionRead";
import { getProceduresTotal } from "../direct_payment/gateway";
import { getFundGroupsTotal } from "../gateway";

/** What a selection is made of: fund-payment groups, or procedures (BSM-072). */
export type SelectionKind = "groups" | "procedures";

/**
 * BSM-072 — the amount a selection would give its bank entry, as the backend
 * totals it: 0 for an empty selection, `null` while no total is known.
 */
export function useSelectionTotal(kind: SelectionKind, ids: string[]): number | null {
  const { data } = useSelectionRead(
    ids,
    kind === "groups" ? getFundGroupsTotal : getProceduresTotal,
  );
  return ids.length === 0 ? 0 : data;
}
