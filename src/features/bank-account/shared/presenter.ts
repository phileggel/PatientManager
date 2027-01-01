import type { BankAccount, BankError } from "@/bindings";
import type { BankAccountFormData, BankAccountRow, FormErrors } from "./types";

/**
 * Layer 3 of the F27 typed-error pipeline: pure code → i18n key mapping for
 * the Bank bounded context. Caller (Layer 4) calls `t(key, params)`. Variants
 * unreachable from the bank-account wire surface (BankEntry / use-case ones)
 * still map to keys so future composites stay typed.
 */
export function formatBankError(err: BankError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    case "BankAccountNameEmpty":
      return { key: "bank:errors.bank_account_name_empty" };
    case "RefundOnlyVariantRejected":
      return { key: "bank:errors.refund_only_variant_rejected" };
    case "AmountNotPositive":
      return { key: "bank:errors.amount_not_positive" };
    case "InvalidTransferDateFormat":
      return { key: "bank:errors.invalid_transfer_date_format" };
    case "BankEntryInvalid":
      return { key: "bank:errors.bank_entry_invalid" };
    case "BankAccountNameAlreadyUsed":
      return { key: "bank:errors.bank_account_name_already_used" };
    case "IbanAlreadyUsed":
      return { key: "bank:errors.iban_already_used" };
    case "BankAccountNotFound":
      return {
        key: "bank:errors.bank_account_not_found",
        params: { id: err.bank_account_id },
      };
    case "ProtectedTechnicalAccount":
      return { key: "bank:errors.protected_technical_account" };
    case "BankAccountHoldsBankEntries":
      return { key: "bank:errors.bank_account_holds_bank_entries" };
    case "TransferNotFound":
      return {
        key: "bank:errors.transfer_not_found",
        params: { id: err.bank_transfer_id },
      };
    case "DatabaseError":
      return { key: "bank:errors.database_error" };
  }
}

/** The keys to show under the fields a refusal names; null when it names none. */
export function bankAccountFieldErrorKeys(err: BankError): FormErrors | null {
  switch (err.code) {
    case "BankAccountNameEmpty":
    case "BankAccountNameAlreadyUsed":
      return { name: formatBankError(err).key };
    case "IbanAlreadyUsed":
      return { iban: formatBankError(err).key };
    default:
      return null;
  }
}

/**
 * BankAccountPresenter - UI Projection of BankAccount Domain Object
 *
 * Transforms the BankAccount domain model into different UI representations:
 * - toRow: For table display (with sorting/filtering)
 * - toFormData: For form editing (only editable fields)
 *
 * This centralizes field extraction logic and makes transformations reusable
 * across different parts of the application.
 */
export const BankAccountPresenter = {
  /**
   * Transform domain BankAccount to UI row data for table display
   * Extracts display fields and adds UI-specific properties
   */
  toRow(bankAccount: BankAccount): BankAccountRow {
    return {
      rowId: crypto.randomUUID(),
      id: bankAccount.id,
      name: bankAccount.name,
      iban: bankAccount.iban,
    };
  },

  /**
   * Transform domain BankAccount to form data for editing
   * Extracts only the fields that users can edit
   * Used for both initial form setup and resetting the form
   */
  toFormData(bankAccount: BankAccount): BankAccountFormData {
    return {
      name: bankAccount.name || "",
      iban: bankAccount.iban || "",
    };
  },
};
