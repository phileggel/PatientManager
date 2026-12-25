/** The order the issues are shown in. */

import type { ReconciliationMatch } from "@/bindings";

function getLineIndex(match: ReconciliationMatch): number {
  return match.data.pdf_line.line_index;
}

/**
 * PDM-040 — sort issues: TooManyMatchIssue first (blocking, must be seen immediately),
 * then all other issues in PDF document order (line_index ascending).
 */
export function sortIssuesByPriority(matches: ReconciliationMatch[]): ReconciliationMatch[] {
  const filtered = [...matches].filter(
    (m) => m.type !== "PerfectSingleMatch" && m.type !== "PerfectGroupMatch",
  );
  const tooMany = filtered
    .filter((m) => m.type === "TooManyMatchIssue")
    .toSorted((a, b) => getLineIndex(a) - getLineIndex(b));
  const others = filtered
    .filter((m) => m.type !== "TooManyMatchIssue")
    .toSorted((a, b) => getLineIndex(a) - getLineIndex(b));
  return [...tooMany, ...others];
}
