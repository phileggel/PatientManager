/**
 * The correction the user accepts on a card, and the key the screen holds it under. The
 * backend judges each correction when the payment is validated.
 */

import type {
  AutoCorrection,
  DbMatch,
  LineRefundSource,
  NormalizedPdfLine,
  NotFoundCandidate,
  ReconciliationMatch,
  SplitPart,
} from "@/bindings";

// ─── Key builders ────────────────────────────────────────────────────────────

export function buildCorrectionKey(anomaly: string, procedureId: string): string {
  return `${anomaly}-${procedureId}`;
}

export function buildNotFoundKey(line: NormalizedPdfLine): string {
  return `CreateProcedure-${line.line_index}`;
}

export function buildLinkProcedureKey(lineIndex: number, procedureId: string): string {
  return `LinkProcedure-${lineIndex}-${procedureId}`;
}

/** One key per negative line: it takes back one procedure. */
export function buildRefundLinkKey(line: NormalizedPdfLine): string {
  return `LinkRefund-${line.line_index}`;
}

export function buildDisputeKey(procedureId: string): string {
  return `DisputeAmount-${procedureId}`;
}

/**
 * Every correction key an issue could possibly hold, regardless of which the
 * user actually accepted. Used to un-handle (PDM-062): clearing all of these
 * from the staged correction state returns the issue to its unresolved,
 * editable form. `TooManyMatchIssue` is unresolvable, so it contributes none.
 */
export function correctionKeysForMatch(match: ReconciliationMatch): string[] {
  let keys: string[];
  switch (match.type) {
    case "SingleMatchIssue": {
      const { procedure_id, anomalies } = match.data.db_match;
      keys = [
        ...anomalies.map((a) => buildCorrectionKey(a, procedure_id)),
        buildDisputeKey(procedure_id),
      ];
      break;
    }
    case "GroupMatchIssue":
      // The distribution always stages an AmountMismatch correction per match
      // (the AmountField), even when AmountMismatch isn't a flagged anomaly.
      keys = match.data.db_matches.flatMap((m) => [
        ...m.anomalies.map((a) => buildCorrectionKey(a, m.procedure_id)),
        buildCorrectionKey("AmountMismatch", m.procedure_id),
        buildDisputeKey(m.procedure_id),
      ]);
      break;
    case "NotFoundIssue":
      keys = [
        buildNotFoundKey(match.data.pdf_line),
        buildRefundLinkKey(match.data.pdf_line),
        ...match.data.nearby_candidates.map((c) =>
          buildLinkProcedureKey(match.data.pdf_line.line_index, c.procedure_id),
        ),
      ];
      break;
    default:
      return [];
  }
  return [...new Set(keys)];
}

// ─── Correction factories ─────────────────────────────────────────────────────

export function buildAutoCorrection(
  anomaly: string,
  pdfLine: NormalizedPdfLine,
  dbMatch: DbMatch,
  customAmount?: number,
): AutoCorrection {
  switch (anomaly) {
    case "AmountMismatch":
      return {
        AmountMismatch: {
          procedure_id: dbMatch.procedure_id,
          pdf_amount: customAmount ?? pdfLine.amount,
        },
      };
    case "FundMismatch":
      return {
        FundMismatch: { procedure_id: dbMatch.procedure_id, pdf_fund_label: pdfLine.fund_name },
      };
    case "DateMismatch":
      return {
        DateMismatch: {
          procedure_id: dbMatch.procedure_id,
          pdf_date: pdfLine.procedure_start_date,
        },
      };
    default:
      throw new Error(`Unknown anomaly type: ${anomaly}`);
  }
}

export function buildLinkProcedureCorrection(
  candidate: NotFoundCandidate,
  pdfLine: NormalizedPdfLine,
): AutoCorrection {
  return {
    LinkProcedure: {
      line_index: pdfLine.line_index,
      procedure_id: candidate.procedure_id,
      pdf_ssn: pdfLine.ssn,
      pdf_fund_label: pdfLine.fund_name,
      payment_date: pdfLine.payment_date,
    },
  };
}

/** A negative line linked to the procedure it takes back (FPA-241). */
export function buildRefundLinkCorrection(
  line: NormalizedPdfLine,
  source: LineRefundSource,
): AutoCorrection {
  return { LinkRefund: { line, source_procedure_id: source.procedure_id } };
}

export function buildDisputeCorrection(procedureId: string, paidAmount: number): AutoCorrection {
  return {
    DisputeAmount: {
      procedure_id: procedureId,
      paid_amount: paidAmount,
    },
  };
}

/** A split of a not-found line into several procedures (FPA-257). */
export function buildSplitCorrection(line: NormalizedPdfLine, parts: SplitPart[]): AutoCorrection {
  return { SplitIntoProcedures: { line, parts } };
}

export function buildNotFoundCorrection(line: NormalizedPdfLine): AutoCorrection {
  return {
    CreateProcedure: {
      ssn: line.ssn,
      patient_name: line.patient_name,
      procedure_date: line.procedure_start_date,
      payment_date: line.payment_date,
      billed_amount: line.amount,
      pdf_fund_label: line.fund_name,
    },
  };
}
