import type { FundPaymentGroupInvalidReason, FundPaymentManualManagementError } from "@/bindings";

/**
 * Layer 3 of the F27 typed-error pipeline for manual fund-payment management.
 * Pure `code → { key }` mapping over the untagged composite
 * (`FundError | ProcedureError | FundPaymentManualManagementTask`). The caller
 * (Layer 4) calls `t(key)`. No runtime dependency on i18next.
 *
 * Exhaustive over the full union (no `default`), so a new wire variant fails to
 * compile here rather than silently dropping. The use-case guard, the REF-240
 * refund-group refusal (`FundError`) and the two reachable BC lookups get
 * specific messages; bounded-context domain invariants
 * that cannot meaningfully surface in this CRUD flow map to the generic
 * `unexpected` key, and the shared infra catch-all maps to `database_error`.
 */
export function formatManualManagementError(err: FundPaymentManualManagementError): {
  key: string;
} {
  switch (err.code) {
    // --- FundPaymentManualManagementTask (use-case guards) ---
    case "GroupLocked":
      return { key: "fund-payment:errors.group_locked" };
    case "GroupHoldsRefund":
      return { key: "fund-payment:errors.group_holds_refund" };

    // --- FundError: REF-240, a refund's group is not deleted directly ---
    case "RefundGroupProtected":
      return { key: "fund-payment:errors.refund_group_protected" };

    // --- FundError: FPM-210, a payment is above 0 ---
    case "TotalAmountNotPositive":
      return { key: "fund-payment:errors.total_not_positive" };

    // --- reachable BC lookups ---
    case "PaymentGroupNotFound":
      return { key: "fund-payment:errors.group_not_found" };

    // --- shared infra catch-all (both BC enums share this code) ---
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
      return { key: "fund-payment:errors.database_error" };

    // --- FundError domain invariants (not expected in this flow) ---
    // FPM-200, FPM-300A — shown under the fields (`paymentFieldErrorKeys`), never as a toast.
    case "FundPaymentGroupInvalid":
    case "FundInvalid":
    case "FundNotFound":
    case "IdentifierAlreadyUsed":
    case "FundIdEmpty":
    case "FundPaymentGroupIdEmpty":
    case "LineProcedureIdEmpty":
    case "BankPaymentAlreadyConfirmed":
    // --- ProcedureError domain invariants (not expected in this flow) ---
    case "ProcedureInvalid":
    case "ProcedureNotFound":
    case "ProcedureStatusNotCreated":
    case "ProcedureStatusNotReconciled":
    case "ProcedureTypeNameEmpty":
    case "DefaultAmountNegative":
    case "ProcedureTypeNotFound":
    case "ProcedureTypeNameDuplicate":
    case "ReservedTypeNotMutable":
    case "RefundReasonTooLong":
    case "InvalidRefundDateFormat":
      return { key: "fund-payment:errors.unexpected" };
  }
}

/** A fund payment form's fields that a refusal names (FPM-200, FPM-300A). */
export type PaymentField = "fund" | "paymentDate" | "procedures";

/** A text per refused field: its i18n key here, its translated message in a form's state. */
export type PaymentFieldErrors = Partial<Record<PaymentField, string>>;

const FIELD_KEYS: Record<FundPaymentGroupInvalidReason, [PaymentField, string]> = {
  FundMissing: ["fund", "fund-payment:form.fund_required"],
  DateMissing: ["paymentDate", "fund-payment:form.payment_date_required"],
  DateInvalid: ["paymentDate", "fund-payment:form.payment_date_invalid"],
  NothingSelected: ["procedures", "fund-payment:form.procedures_required"],
  ProcedureRefused: ["procedures", "fund-payment:form.procedure_refused"],
};

/**
 * The message keys of a refused fund payment form, one per refused field
 * (FPM-200, FPM-300A); null when the refusal is not about the form's fields.
 */
export function paymentFieldErrorKeys(
  err: FundPaymentManualManagementError,
): PaymentFieldErrors | null {
  if (err.code !== "FundPaymentGroupInvalid") return null;
  return Object.fromEntries(err.reasons.map((reason) => FIELD_KEYS[reason]));
}
