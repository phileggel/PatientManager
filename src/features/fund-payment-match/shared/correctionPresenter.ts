/**
 * The correction the user accepts on a card, and the key the screen holds it under. The
 * backend judges each correction when the payment is validated.
 */

import type {
  AnomalyType,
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

/** What differs, as the cards name it. */
export function anomalyLabelKey(anomaly: AnomalyType): string {
  if (anomaly === "AmountMismatch") return "results.badge.amount_mismatch";
  if (anomaly === "FundMismatch") return "results.badge.fund_mismatch";
  return "results.badge.date_mismatch";
}

// ─── What is left to settle ──────────────────────────────────────────────────

/** What differs between a procedure and its line and is neither corrected nor disputed. */
export function openDifferences(
  { procedure_id, anomalies }: DbMatch,
  acceptedKeys: ReadonlySet<string>,
): AnomalyType[] {
  return anomalies.filter(
    (anomaly) =>
      !acceptedKeys.has(buildCorrectionKey(anomaly, procedure_id)) &&
      !(anomaly === "AmountMismatch" && acceptedKeys.has(buildDisputeKey(procedure_id))),
  );
}

/** The nearby procedure a line not found is linked to, once chosen. */
export function linkedCandidate(
  line: NormalizedPdfLine,
  candidates: NotFoundCandidate[],
  acceptedKeys: ReadonlySet<string>,
): NotFoundCandidate | undefined {
  return candidates.find((candidate) =>
    acceptedKeys.has(buildLinkProcedureKey(line.line_index, candidate.procedure_id)),
  );
}

/** A nearby procedure as the one its line takes (FPA-240A). */
export function asMatch(candidate: NotFoundCandidate): DbMatch {
  const { procedure_id, procedure_date, fund_id, amount, differences } = candidate;
  return { procedure_id, procedure_date, fund_id, amount, anomalies: differences };
}

/** The one procedure an issue compares with its line: the one found, or the one linked. */
export function comparedProcedure(
  match: ReconciliationMatch,
  acceptedKeys: ReadonlySet<string>,
): DbMatch | null {
  if (match.type === "SingleMatchIssue") return match.data.db_match;
  if (match.type !== "NotFoundIssue") return null;
  const { pdf_line, nearby_candidates } = match.data;
  const linked = linkedCandidate(pdf_line, nearby_candidates, acceptedKeys);
  return linked ? asMatch(linked) : null;
}

/** PDM-022 — whether an issue is a link with a difference left to settle. */
export function isLinkBeingSettled(
  match: ReconciliationMatch,
  acceptedKeys: ReadonlySet<string>,
): boolean {
  if (match.type !== "NotFoundIssue") return false;
  const linked = comparedProcedure(match, acceptedKeys);
  return linked !== null && openDifferences(linked, acceptedKeys).length > 0;
}

function correctionKeysOfProcedure({ procedure_id, anomalies }: DbMatch): string[] {
  return [
    ...anomalies.map((a) => buildCorrectionKey(a, procedure_id)),
    buildDisputeKey(procedure_id),
  ];
}

/**
 * Every correction key an issue could possibly hold, regardless of which the
 * user actually accepted; of the nearby procedures, the corrections of the one linked
 * only, another line may hold the others'. Used to un-handle (PDM-062): clearing all of these
 * from the staged correction state returns the issue to its unresolved,
 * editable form. `TooManyMatchIssue` is unresolvable, so it contributes none.
 */
export function correctionKeysForMatch(
  match: ReconciliationMatch,
  acceptedKeys: ReadonlySet<string>,
): string[] {
  let keys: string[];
  switch (match.type) {
    case "SingleMatchIssue":
      keys = correctionKeysOfProcedure(match.data.db_match);
      break;
    case "GroupMatchIssue":
      // The distribution always stages an AmountMismatch correction per match
      // (the AmountField), even when AmountMismatch isn't a flagged anomaly.
      keys = match.data.db_matches.flatMap((m) => [
        ...m.anomalies.map((a) => buildCorrectionKey(a, m.procedure_id)),
        buildCorrectionKey("AmountMismatch", m.procedure_id),
        buildDisputeKey(m.procedure_id),
      ]);
      break;
    case "NotFoundIssue": {
      const linked = comparedProcedure(match, acceptedKeys);
      keys = [
        buildNotFoundKey(match.data.pdf_line),
        buildRefundLinkKey(match.data.pdf_line),
        ...match.data.nearby_candidates.map((c) =>
          buildLinkProcedureKey(match.data.pdf_line.line_index, c.procedure_id),
        ),
        ...(linked ? correctionKeysOfProcedure(linked) : []),
      ];
      break;
    }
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
      pdf_amount: pdfLine.amount,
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
      line_index: line.line_index,
      ssn: line.ssn,
      patient_name: line.patient_name,
      procedure_date: line.procedure_start_date,
      billed_amount: line.amount,
      pdf_fund_label: line.fund_name,
    },
  };
}
