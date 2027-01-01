import type {
  FundPaymentReconciliationError,
  ReportPdfError,
  SplitPartInvalidReason,
} from "@/bindings";

/** The messages of a refused split (PDM-076): one for the split, one per row field. */
export interface SplitFieldErrorKeys {
  split?: string;
  parts: { date?: string; amount?: string }[];
}

const SPLIT_PART_KEYS: Record<SplitPartInvalidReason, ["date" | "amount", string]> = {
  DateEmpty: ["date", "fund-payment-match:split.errors.date_empty"],
  DateInvalid: ["date", "fund-payment-match:split.errors.date_invalid"],
  DateOutOfRange: ["date", "fund-payment-match:split.errors.date_out_of_range"],
  AmountEmpty: ["amount", "fund-payment-match:split.errors.amount_empty"],
  AmountWrongSign: ["amount", "fund-payment-match:split.errors.amount_wrong_sign"],
};

/**
 * The i18n keys to show for a refused split (PDM-076): under the total for the
 * split's own reason, under each row's date or amount for that row's; null when
 * the error is not a split refusal (it then goes to a snackbar).
 */
export function splitFieldErrorKeys(
  err: FundPaymentReconciliationError,
): SplitFieldErrorKeys | null {
  if (err.code !== "SplitInvalid") return null;
  const split = err.reasons.includes("NoPart")
    ? "fund-payment-match:split.errors.no_part"
    : err.reasons.includes("TotalMismatch")
      ? "fund-payment-match:split.errors.total_mismatch"
      : undefined;
  const parts = err.parts.map((reasons) =>
    Object.fromEntries(reasons.map((reason) => SPLIT_PART_KEYS[reason])),
  );
  return { split, parts };
}

/**
 * Error state stored by the reconciliation hook (Layer 2). Either a typed
 * backend error from a gateway `Result`, or `unexpected` for a JS/IPC exception
 * caught outside the typed-Result contract (transport failure, thrown bug).
 * Keeping the typed error un-translated in state is the F27 requirement —
 * translation happens at Layer 4 via `presentReconciliationErrorState`.
 */
export type ReconciliationErrorState =
  { kind: "typed"; error: FundPaymentReconciliationError } | { kind: "unexpected" };

/**
 * Layer 3 entry point for the hook's error state. Maps the union to a
 * `{ key, params }` the component translates; the `unexpected` case maps to the
 * generic unknown-error key. Delegates the typed case to
 * `formatReconciliationError` so the exhaustive code mapping lives in one place.
 */
export function presentReconciliationErrorState(state: ReconciliationErrorState): {
  key: string;
  params?: Record<string, string | number>;
} {
  return state.kind === "unexpected"
    ? { key: "fund-payment-match:modal.error.unknown" }
    : formatReconciliationError(state.error);
}

/**
 * Layer 3 of the F27 typed-error pipeline for the fund-payment reconciliation
 * use case. Pure `code → { key, params }` mapping over the untagged composite
 * (`FundError | PatientError | ProcedureError | FundPaymentReconciliationTask`).
 * The caller (Layer 4) calls `t(key, params)`. No runtime dependency on i18next.
 *
 * Exhaustive over the full union (no `default`), so a new wire variant fails to
 * compile here rather than silently dropping. The use-case `Task` guards get
 * specific messages; bounded-context domain invariants that cannot meaningfully
 * surface in this flow map to the generic `unexpected` key, and the shared
 * infra catch-all maps to `database_error`.
 */
export function formatReconciliationError(err: FundPaymentReconciliationError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    // --- FundPaymentReconciliationTask (use-case guards) ---
    // FPA-052 — imported since the statement was read.
    case "PaymentAlreadyImported":
      return { key: "fund-payment-match:errors.payment_already_imported" };
    // FPA-249 (#378) — a procedure of the statement was deleted since it was read.
    case "ProcedureNotFound":
      return { key: "fund-payment-match:errors.procedure_gone" };
    case "NoValidCandidatesAfterCorrections":
      return { key: "fund-payment-match:errors.no_valid_candidates_after_corrections" };
    case "InvalidDateRange":
      return { key: "fund-payment-match:errors.invalid_date_range" };
    case "PdfPathRejected":
      return { key: "fund-payment-match:errors.pdf_path_rejected" };
    case "PdfExtractionFailed":
      return { key: "fund-payment-match:errors.pdf_extraction_failed" };
    // FPA-075 — the aggregate's own refusal, answered before anything is written.
    case "TotalAmountNotPositive":
      return { key: "fund-payment-match:errors.group_total_not_positive" };
    case "PdfHasNoText":
      return { key: "fund-payment-match:errors.pdf_has_no_text" };
    case "PdfHasNoLine":
      return { key: "fund-payment-match:errors.no_valid_candidates" };
    case "SplitInvalid":
      return { key: "fund-payment-match:errors.split_invalid" };
    // FPA-211 — the screen never stages a dispute with an amount correction (PDM-030).
    case "DisputedAmountCorrected":
      return { key: "fund-payment-match:errors.unexpected" };
    // PDM-082 — a group dispute can type one procedure's paid amount out of range.
    case "DisputedAmountOutOfRange":
      return { key: "fund-payment-match:errors.disputed_amount_out_of_range" };
    // FPA-243 — a source may have been refunded since the statement was read.
    case "RefundSourceNotEligible":
      return { key: "fund-payment-match:errors.refund_source_not_eligible" };
    // PDM-083 — the cards offer a procedure once, but a match may hold it too (FPA-248).
    case "ProcedureLinkedTwice":
      return { key: "fund-payment-match:errors.procedure_linked_twice" };
    // PDM-104 — changed since the statement was read (FPA-240B).
    case "LinkedProcedureDiffers":
      return { key: "fund-payment-match:errors.linked_procedure_differs" };
    // PDM-105 — the screen settles both; the backend refuses what it let through.
    case "LineAmountsDiffer":
    case "MatchedProcedureDiffers":
      return { key: "fund-payment-match:errors.line_not_settled" };
    // FPA-243 — the card offers neither of these links.
    case "RefundSourceLinkedTwice":
    case "LinkedLineNotNegative":
      return { key: "fund-payment-match:errors.unexpected" };

    // --- shared infra catch-all (BC enums + Task all share this code) ---
    // PRO-333 — a procedure read this feature never asks for.
    // PRO-350 — a procedure this feature never adds.
    case "DayAlreadyHasProcedure":
    // PRO-190, REF-200, PRO-340A, PRO-341A — an edit or a write-off this feature never asks for.
    case "ProcedureAlreadyWrittenOff":
    case "ProcedureDeleteBlocked":
    case "ProcedureEditTypeOnly":
    case "ExpectedPaymentMethodNotEditable":
    case "RefundProcedureNotEditable":
    case "ProcedureAwaitsNothing":
    case "ProcedureNotWrittenOff":
    case "UnpaidPeriodInvalid":
    case "DatabaseError":
      return { key: "fund-payment-match:errors.database_error" };

    // --- FundError domain invariants (not expected in this flow) ---
    case "FundPaymentGroupInvalid":
    case "FundInvalid":
    case "FundNotFound":
    case "IdentifierAlreadyUsed":
    case "FundIdEmpty":
    case "RefundGroupProtected":
    case "FundPaymentGroupIdEmpty":
    case "LineProcedureIdEmpty":
    case "PaymentGroupNotFound":
    case "BankPaymentAlreadyConfirmed":
    // --- PatientError domain invariants ---
    case "NameEmpty":
    case "NonAnonymousRequiresName":
    case "InvalidSsn":
    case "SsnAlreadyUsed":
    case "PatientNotFound":
    // --- ProcedureError domain invariants ---
    case "ProcedureInvalid":
    case "ProcedureStatusNotCreated":
    case "ProcedureStatusNotReconciled":
    case "ProcedureTypeNameEmpty":
    case "DefaultAmountNegative":
    case "ProcedureTypeNotFound":
    case "ProcedureTypeNameDuplicate":
    case "ReservedTypeNotMutable":
    case "RefundReasonTooLong":
    case "InvalidRefundDateFormat":
      return { key: "fund-payment-match:errors.unexpected" };
  }
}

/**
 * Layer 3 of the F27 pipeline for the report-PDF command
 * (`export_and_open_fund_reconciliation_report_pdf`). The report flow surfaces a
 * single "export failed" toast regardless of cause, so every `ReportPdfError`
 * code maps to one key — but the switch is exhaustive (no `default`), so a new
 * wire variant fails to compile here rather than silently dropping.
 */
export function formatReportPdfError(err: ReportPdfError): { key: string } {
  switch (err.code) {
    case "InvalidRequest":
    case "PdfGenerationFailed":
    case "WriteFailed":
    case "OpenFailed":
      return { key: "fund-payment-match:modal.report.error.export_failed" };
  }
}
