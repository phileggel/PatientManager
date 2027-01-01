/** What the card of a line not found offers of the nearby procedures (FPA-161). */

import type {
  AutoCorrection,
  ExpectedPaymentMethod,
  NotFoundCandidate,
  ReconciliationMatch,
} from "@/bindings";

type NotFoundData = Extract<ReconciliationMatch, { type: "NotFoundIssue" }>["data"];

/** PDM-068 — the nearby procedures of a line, but for those linked to another line. */
export function offeredNearbyCandidates(
  { pdf_line, nearby_candidates }: NotFoundData,
  autoCorrections: ReadonlyMap<string, AutoCorrection>,
): NotFoundCandidate[] {
  const taken = new Set<string>();
  for (const { LinkProcedure: link } of autoCorrections.values()) {
    if (link && link.line_index !== pdf_line.line_index) taken.add(link.procedure_id);
  }
  return nearby_candidates.filter((candidate) => !taken.has(candidate.procedure_id));
}

/** FPA-161 — the text of the payment a nearby procedure waits for; none for a fund's. */
export const EXPECTED_PAYMENT_KEYS: Record<ExpectedPaymentMethod, string | null> = {
  FUND: null,
  CHECK: "results.nearby.expected_check",
  BANK_CARD: "results.nearby.expected_bank_card",
  CASH: "results.nearby.expected_cash",
};
