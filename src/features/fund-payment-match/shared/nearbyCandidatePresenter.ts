/** What the card of a line not found offers of the nearby procedures (FPA-161). */

import type { AutoCorrection, NotFoundCandidate, ReconciliationMatch } from "@/bindings";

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
