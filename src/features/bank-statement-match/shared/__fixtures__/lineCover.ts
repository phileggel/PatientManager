import type { ChosenItems, LineCover } from "@/bindings";

/** Answers `getBankLineCover` as the backend does, for items of these amounts. */
export function coverFrom(amountOf: Record<string, number>) {
  return async (lineAmount: number, chosen: ChosenItems) => {
    const ids = chosen.type === "Groups" ? chosen.group_ids : chosen.procedure_ids;
    const covered = ids.reduce((sum, id) => sum + (amountOf[id] ?? 0), 0);
    const extent = covered < lineAmount ? "Short" : covered === lineAmount ? "Exact" : "Over";
    const data: LineCover = {
      covered_amount: covered,
      gap_amount: Math.abs(lineAmount - covered),
      extent,
    };
    return { success: true as const, data };
  };
}
