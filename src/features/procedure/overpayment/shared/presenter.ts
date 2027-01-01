import type { OverpaymentError, OverpaymentInvalidReason, ProcedureStatus } from "@/bindings";

/**
 * Layer 3 of the F27 typed-error pipeline for the overpayment use case.
 * Pure `code → { key, params }` mapping over the untagged composite
 * (`ProcedureError | OverpaymentTask`). The caller (Layer 4) calls
 * `t(key, params)`. No runtime dependency on i18next.
 *
 * Exhaustive over the full union. ProcedureError variants unreachable from
 * the overpayment wire surface (type/patient domain invariants) map to the
 * generic `database_error` key.
 */
export function formatOverpaymentError(err: OverpaymentError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    // --- OverpaymentTask (use-case guards) ---
    case "SourceProcedureNotFound":
      return { key: "overpayment:errors.source_procedure_not_found" };
    case "SourceNotRefundable":
      return { key: "overpayment:errors.source_not_refundable" };
    case "BankAccountNotFound":
      return { key: "overpayment:errors.bank_account_not_found" };
    case "SourceHasNoFund":
      return { key: "overpayment:errors.source_has_no_fund" };
    case "RefundRecordNotFound":
      return { key: "overpayment:errors.refund_record_not_found" };
    case "LineNotLinkable":
      return { key: "overpayment:errors.line_not_linkable" };
    // --- ProcedureError (BC) variants reachable via composite ---
    case "ProcedureNotFound":
      return { key: "overpayment:errors.source_procedure_not_found" };
    case "InvalidRefundDateFormat":
      return { key: "overpayment:errors.invalid_refund_date" };
    case "RefundReasonTooLong":
      return { key: "overpayment:errors.reason_too_long" };
    // --- shared infra + ProcedureError domain invariants (not reachable from overpayment) ---
    // REF-045 — shown under the fields (`refundFieldErrorKeys`), never as a toast.
    case "OverpaymentInvalid":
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
    // REF-100 — nothing was written, as for a database error: the same message.
    case "RefundGroupInvalid":
    case "DatabaseError":
    case "ProcedureInvalid":
    case "ProcedureStatusNotCreated":
    case "ProcedureStatusNotReconciled":
    case "ProcedureTypeNameEmpty":
    case "DefaultAmountNegative":
    case "ProcedureTypeNotFound":
    case "ProcedureTypeNameDuplicate":
    case "ReservedTypeNotMutable":
      return { key: "overpayment:errors.database_error" };
  }
}

/** A refund form's fields that a refusal names (REF-045). */
export type RefundField = "refundDate" | "transferType" | "bankAccountId" | "reason";

/** A text per refused field: its i18n key here, its translated message in the form's state. */
export type RefundFieldErrors = Partial<Record<RefundField, string>>;

const FIELD_KEYS: Record<OverpaymentInvalidReason, [RefundField, string]> = {
  DateMissing: ["refundDate", "overpayment:error.refund_date_required"],
  DateInvalid: ["refundDate", "overpayment:error.refund_date_invalid"],
  DateInFuture: ["refundDate", "overpayment:error.refund_date_future"],
  DateBeforePayment: ["refundDate", "overpayment:error.refund_date_before_payment"],
  TransferTypeMissing: ["transferType", "overpayment:error.payment_method"],
  TransferTypeRejected: ["transferType", "overpayment:errors.transfer_type_rejected"],
  BankAccountMissing: ["bankAccountId", "overpayment:error.bank_account"],
  ReasonTooLong: ["reason", "overpayment:error.reason_too_long"],
};

/**
 * The message keys of a refused refund, one per refused field (REF-045);
 * null when the refusal is not about the form's fields.
 */
export function refundFieldErrorKeys(err: OverpaymentError): RefundFieldErrors | null {
  if (err.code !== "OverpaymentInvalid") return null;
  return Object.fromEntries(err.reasons.map((reason) => FIELD_KEYS[reason]));
}

/** A status as a sentence names it: what the list's badge says, the import apart. */
export function statusNameKey(status: ProcedureStatus): string {
  if (status === "FUND_PAID") return "procedure:status.paid";
  return `procedure:status.${status.toLowerCase()}`;
}

/** REF-252 — a source's gap with the line: its text and the amount it names; null for none. */
export function gapText(gap: number): { key: string; amount: number } | null {
  if (gap === 0) return null;
  return gap > 0
    ? { key: "overpayment:link.gap_more", amount: gap }
    : { key: "overpayment:link.gap_less", amount: -gap };
}
