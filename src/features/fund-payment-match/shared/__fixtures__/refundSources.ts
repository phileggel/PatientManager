/** Fixtures for a negative line and what it may take back (FPA-241). */

import type {
  LineRefundSource,
  LineRefundSources,
  NormalizedPdfLine,
  ReconciliationMatch,
} from "@/bindings";

export const NO_SOURCES: LineRefundSources = { exact: [], nearby: [] };

/** The fund's -76,80 € of 14/09/2026. */
export function takenBackLine(line_index: number): NormalizedPdfLine {
  return {
    line_index,
    payment_date: "2026-11-20",
    invoice_number: `${line_index}`,
    fund_name: "CPAM n° 931",
    patient_name: "EXEMPLE CLAIRE",
    ssn: "2850693000001",
    nature: "SF",
    procedure_start_date: "2026-09-14",
    procedure_end_date: "2026-09-14",
    is_period: false,
    amount: -76800,
  };
}

export function refundSource(overrides: Partial<LineRefundSource> = {}): LineRefundSource {
  return {
    procedure_id: "paid-1",
    patient_name: "Claire EXEMPLE",
    ssn: "2850693000001",
    procedure_date: "2026-09-14",
    received_amount: 76800,
    payment_status: "FUND_PAID",
    gap: 0,
    has_other_ssn: false,
    ...overrides,
  };
}

export function takenBackIssue(
  line_index: number,
  refund_sources: LineRefundSources = { exact: [refundSource()], nearby: [] },
): Extract<ReconciliationMatch, { type: "NotFoundIssue" }> {
  return {
    type: "NotFoundIssue",
    data: {
      pdf_line: takenBackLine(line_index),
      nearby_candidates: [],
      ssn_holder: null,
      refund_sources,
    },
  };
}
