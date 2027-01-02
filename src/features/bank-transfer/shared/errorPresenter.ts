import type { BankEntryInvalidReason, BankManualMatchError } from "@/bindings";
import type { BankEntryKind } from "./presenter";

/**
 * Layer 3 of the F27 typed-error pipeline for manual bank-transfer matching.
 * Pure `code → { key, params? }` mapping over the untagged composite
 * (`BankError | FundError | ProcedureError | BankManualMatchTask`). The caller
 * (Layer 4) calls `t(key, params)`. No runtime dependency on i18next.
 *
 * Exhaustive over the full union (no `default`), so a new wire variant fails to
 * compile here rather than silently dropping. The use-case guard, the reachable
 * bank/fund lookups, and the shared infra catch-all get specific messages;
 * bounded-context domain invariants that cannot surface in this matching flow
 * map to the generic `unexpected` key. Keys are namespace-qualified so the
 * caller's bound namespace does not matter.
 */
export function formatBankManualMatchError(err: BankManualMatchError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    // --- BankManualMatchTask (use-case guard) ---
    case "WrongTransferType":
      return { key: "bank:errors.wrong_transfer_type" };
    // BSM-053 — a selected procedure that is not an open procedure of the wire's fund.
    case "ProcedureNotOpen":
      return { key: "bank:errors.procedure_not_open", params: { id: err.procedure_id } };

    // --- reachable bank-BC errors ---
    case "TransferNotFound":
      return { key: "bank:errors.transfer_not_found", params: { id: err.bank_transfer_id } };
    case "AmountNotPositive":
      return { key: "bank:errors.amount_not_positive" };
    case "InvalidTransferDateFormat":
      return { key: "bank:errors.invalid_transfer_date_format" };
    // BSM-020, BSM-030 — when it names no field: each field's comes from bankEntryFieldErrorKeys.
    case "BankEntryInvalid":
      return { key: "bank:errors.bank_entry_invalid" };
    case "RefundOnlyVariantRejected":
      return { key: "bank:errors.refund_only_variant_rejected" };
    case "BankAccountNotFound":
      return { key: "bank:errors.bank_account_not_found", params: { id: err.bank_account_id } };

    // --- reachable fund-BC lookup ---
    case "PaymentGroupNotFound":
      return {
        key: "bank:errors.payment_group_not_found",
        params: { id: err.fund_payment_group_id },
      };
    // BSM-037 — a group a bank entry already settled.
    case "BankPaymentAlreadyConfirmed":
      return {
        key: "bank:errors.payment_group_already_settled",
        params: { id: err.fund_payment_group_id },
      };
    // BSM-036 — a selected procedure deleted since it was listed.
    case "ProcedureNotFound":
      return { key: "bank:errors.procedure_not_found", params: { id: err.procedure_id } };
    // BSM-039 — a selected procedure that is no longer Created.
    case "ProcedureStatusNotCreated":
      return { key: "bank:errors.procedure_not_created", params: { id: err.procedure_id } };
    // BSM-037A — a group the wire settles holds a procedure that is not reconciled.
    case "ProcedureStatusNotReconciled":
      return { key: "bank:errors.procedure_not_reconciled", params: { id: err.procedure_id } };

    // --- shared infra catch-all (Bank/Fund/Procedure all emit this) ---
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
      return { key: "bank:errors.database_error" };

    // --- BankError variants not reachable from this flow ---
    case "BankAccountNameEmpty":
    case "IbanAlreadyUsed":
    case "BankAccountNameAlreadyUsed":
    case "ProtectedTechnicalAccount":
    case "BankAccountHoldsBankEntries":
    // --- FundError domain invariants (not expected in this flow) ---
    case "FundPaymentGroupInvalid":
    case "FundInvalid":
    case "FundNotFound":
    case "IdentifierAlreadyUsed":
    case "FundIdEmpty":
    case "TotalAmountNotPositive":
    case "RefundGroupProtected":
    case "FundPaymentGroupIdEmpty":
    case "LineProcedureIdEmpty":
    // --- ProcedureError domain invariants + lookups (not expected in this flow) ---
    case "ProcedureInvalid":
    case "ProcedureTypeNameEmpty":
    case "DefaultAmountNegative":
    case "ProcedureTypeNotFound":
    case "ProcedureTypeNameDuplicate":
    case "ReservedTypeNotMutable":
    case "RefundReasonTooLong":
    case "InvalidRefundDateFormat":
      return { key: "bank:errors.unexpected" };
  }
}

/** The i18n keys shown under each field of a bank entry form (BSM-023). */
export interface BankEntryFieldErrorKeys {
  transferDate?: string;
  bankAccount?: string;
}

// An empty selection names no field: the window never sends one (#642).
const FIELD_KEYS: Partial<Record<BankEntryInvalidReason, [keyof BankEntryFieldErrorKeys, string]>> =
  {
    AccountMissing: ["bankAccount", "transfer.validate.bank_account_required"],
    DateMissing: ["transferDate", "transfer.validate.date_required"],
    DateInvalid: ["transferDate", "transfer.validate.date_invalid"],
  };

const PAYMENT_DATE_MISSING: [keyof BankEntryFieldErrorKeys, string] = [
  "transferDate",
  "transfer.direct.date_required",
];

/**
 * The message keys of a refused bank entry form, one per refused field
 * (BSM-020, BSM-030); null when the refusal names no field, an empty selection
 * included: it is then a snackbar's (BSM-023).
 */
export function bankEntryFieldErrorKeys(
  err: BankManualMatchError,
  kind: BankEntryKind,
): BankEntryFieldErrorKeys | null {
  if (err.code !== "BankEntryInvalid") return null;
  const entries = err.reasons.flatMap((reason) => {
    const entry =
      kind === "direct" && reason === "DateMissing" ? PAYMENT_DATE_MISSING : FIELD_KEYS[reason];
    return entry ? [entry] : [];
  });
  return entries.length > 0 ? Object.fromEntries(entries) : null;
}
