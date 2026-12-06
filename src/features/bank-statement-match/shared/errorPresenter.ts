import type { BankError, BankStatementReconciliationError } from "@/bindings";

/**
 * Layer 3 of the F27 typed-error pipeline for bank-statement reconciliation.
 * Pure `code → { key }` mapping over the untagged composite
 * (`BankError | FundError | BankStatementReconciliationTask`). The caller
 * (Layer 4) calls `t(key)`. No runtime dependency on i18next.
 *
 * Exhaustive over the full union (no `default`), so a new wire variant fails to
 * compile here rather than silently dropping. R26's `NoSepaCreditLines` gets the
 * dedicated guidance message; every other code maps to the generic
 * `unknownError` (the workflow surfaces a single error step either way). Keys are
 * namespace-qualified so the caller's bound namespace does not matter.
 */
export function formatBankStatementError(err: BankStatementReconciliationError): { key: string } {
  switch (err.code) {
    // R26 — dedicated "no SEPA lines" guidance.
    case "NoSepaCreditLines":
      return { key: "bank:statement.modal.no_vir_sepa_lines" };

    // --- BankStatementReconciliationTask (other use-case guards) ---
    case "HomeDirUnresolved":
    case "PathRejected":
    case "PdfExtractionFailed":
    case "InvalidConfirmedMatchDate":
    // BAS-044 — reached only from the label-mapping review screen
    case "LabelMappingNotFound":
    case "DatabaseError":
    // --- BankError (reachable via create_transfer / find_account_by_iban) ---
    case "BankAccountNameEmpty":
    case "RefundOnlyVariantRejected":
    case "AmountNotPositive":
    case "InvalidTransferDateFormat":
    case "BankEntryInvalid":
    case "IbanAlreadyUsed":
    case "BankAccountNameAlreadyUsed":
    case "BankAccountNotFound":
    case "ProtectedTechnicalAccount":
    case "BankAccountHoldsBankEntries":
    case "TransferNotFound":
    // --- FundError (reachable via read_all_funds / read_all_groups) ---
    case "FundPaymentGroupInvalid":
    case "FundInvalid":
    case "FundIdEmpty":
    case "TotalAmountNotPositive":
    case "InvalidPaymentDateFormat":
    case "RefundGroupProtected":
    case "FundPaymentGroupIdEmpty":
    case "LineProcedureIdEmpty":
    case "PaymentGroupNotFound":
    case "BankPaymentAlreadyConfirmed":
    // --- draft-engine correction guards (BAS-064/090/094); the reconciliation
    // view maps these to dedicated messages via reconciliationPresenter —
    // this gate-level presenter only needs the generic fallback ---
    case "AssignmentOverflow":
    case "GroupNotEligible":
    case "GroupAlreadyConsumed":
    case "ProcedureNotEligible":
    case "ProcedureAlreadyConsumed":
    case "LineNotFound":
    case "FundNotFound":
    case "IdentifierAlreadyUsed":
      return { key: "bank:statement.modal.unknown_error" };
  }
}

/**
 * BAS-016 — the inline create-account form's reason: a taken IBAN and a taken
 * name (BAC-013) each get their own message, every other code the generic one.
 */
export function formatCreateAccountError(err: BankError): { key: string } {
  switch (err.code) {
    case "IbanAlreadyUsed":
      return { key: "bank:statement.modal.create_account.error_iban_already_used" };
    case "BankAccountNameAlreadyUsed":
      return { key: "bank:errors.bank_account_name_already_used" };
    default:
      return { key: "bank:statement.modal.create_account.error_unknown" };
  }
}
