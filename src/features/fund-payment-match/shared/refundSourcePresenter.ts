/**
 * What the card of a negative line shows (FPA-241): the sources it offers, the one
 * chosen, and the texts of a source.
 */

import type {
  AutoCorrection,
  LineRefundSource,
  LineRefundSources,
  NormalizedPdfLine,
  ProcedureStatus,
  ReconciliationMatch,
} from "@/bindings";
import { buildRefundLinkKey } from "./correctionPresenter";

type NotFoundData = Extract<ReconciliationMatch, { type: "NotFoundIssue" }>["data"];

/** REF-251 — the sources of a line, but for those chosen for another line. */
export function offeredRefundSources(
  { pdf_line, refund_sources }: NotFoundData,
  autoCorrections: ReadonlyMap<string, AutoCorrection>,
): LineRefundSources {
  const taken = new Set<string>();
  for (const correction of autoCorrections.values()) {
    if (
      "LinkRefund" in correction &&
      correction.LinkRefund.line.line_index !== pdf_line.line_index
    ) {
      taken.add(correction.LinkRefund.source_procedure_id);
    }
  }
  const isFree = (source: LineRefundSource) => !taken.has(source.procedure_id);
  return {
    exact: refund_sources.exact.filter(isFree),
    nearby: refund_sources.nearby.filter(isFree),
  };
}

/** FPA-440B, FPA-450 — the user chooses: nothing is staged for this line in their place. */
export function hasRefundSource(
  data: NotFoundData,
  autoCorrections: ReadonlyMap<string, AutoCorrection>,
): boolean {
  const { exact, nearby } = offeredRefundSources(data, autoCorrections);
  return exact.length + nearby.length > 0;
}

/** The source a line is linked to, once chosen. */
export function chosenRefundSource(
  line: NormalizedPdfLine,
  sources: LineRefundSources,
  autoCorrections: ReadonlyMap<string, AutoCorrection>,
): LineRefundSource | undefined {
  const correction = autoCorrections.get(buildRefundLinkKey(line));
  if (!correction || !("LinkRefund" in correction)) return undefined;
  const id = correction.LinkRefund.source_procedure_id;
  return [...sources.exact, ...sources.nearby].find((source) => source.procedure_id === id);
}

/** The status of a source, named as the list's badge does. */
export function sourceStatusKey(status: ProcedureStatus): string {
  return status === "FUND_PAID"
    ? "procedure:status.paid"
    : `procedure:status.${status.toLowerCase()}`;
}

/** REF-252 — a source's gap with the line: its text and the amount it names; null for none. */
export function sourceGapText(gap: number): { key: string; amount: number } | null {
  if (gap === 0) return null;
  return gap > 0
    ? { key: "overpayment:link.gap_more", amount: gap }
    : { key: "overpayment:link.gap_less", amount: -gap };
}
