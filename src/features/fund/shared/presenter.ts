import type { Fund, FundError, FundInvalidReason, ProcedureOrchestrationError } from "@/bindings";
import type { FormErrors, FundFormData, FundRow } from "./types";

const FIELD_ERROR_KEYS: Record<FundInvalidReason, [keyof FundFormData, string]> = {
  IdentifierEmpty: ["fund_identifier", "fund:form.identifier_required"],
  NameEmpty: ["name", "fund:form.name_required"],
};

/**
 * The i18n key to show under each field the backend refused, or null when the
 * error is not about the form's fields (it then goes to a toast).
 */
export function fundFieldErrorKeys(err: FundError): FormErrors | null {
  if (err.code === "IdentifierAlreadyUsed") {
    return { fund_identifier: "fund:form.identifier_already_used" };
  }
  if (err.code !== "FundInvalid") return null;
  return Object.fromEntries(err.reasons.map((reason) => FIELD_ERROR_KEYS[reason]));
}

/**
 * Layer 3 of the F27 typed-error pipeline: pure code → i18n key mapping for
 * the Fund bounded context. Caller (Layer 4) calls `t(key, params)`.
 */
export function formatFundError(err: FundError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    case "FundInvalid":
      return {
        key: err.reasons.includes("IdentifierEmpty")
          ? "fund:errors.fund_identifier_empty"
          : "fund:errors.fund_name_empty",
      };
    case "FundNotFound":
      return { key: "fund:errors.fund_not_found" };
    case "IdentifierAlreadyUsed":
      return { key: "fund:errors.identifier_already_used" };
    case "FundIdEmpty":
      return { key: "fund:errors.fund_id_empty" };
    case "TotalAmountNotPositive":
      return { key: "fund:errors.total_amount_not_positive" };
    case "InvalidPaymentDateFormat":
      return { key: "fund:errors.invalid_payment_date_format" };
    case "RefundGroupProtected":
      return { key: "fund:errors.refund_group_protected" };
    case "FundPaymentGroupIdEmpty":
      return { key: "fund:errors.fund_payment_group_id_empty" };
    case "LineProcedureIdEmpty":
      return { key: "fund:errors.line_procedure_id_empty" };
    case "PaymentGroupNotFound":
      return {
        key: "fund:errors.payment_group_not_found",
        params: { id: err.fund_payment_group_id },
      };
    // Raised by a bank entry's settlement only (BSM-037), never by the fund flows;
    // a fund payment form's refusals (FPM-200) belong to the fund-payment feature.
    case "BankPaymentAlreadyConfirmed":
    case "FundPaymentGroupInvalid":
    case "DatabaseError":
      return { key: "fund:errors.database_error" };
  }
}

/**
 * The fund deletion's refusal (PRO-291), or the generic failure: `delete_fund`
 * raises no other code of the use case's union.
 */
export function formatFundDeletionError(err: ProcedureOrchestrationError): {
  key: string;
  params?: Record<string, string | number>;
} {
  if (err.code === "FundInUse") {
    return {
      key: "fund:errors.in_use",
      params: { procedures: err.procedure_count, groups: err.payment_group_count },
    };
  }
  return { key: "fund:errors.database_error" };
}

/**
 * FundPresenter - UI Projection of Fund Domain Object
 *
 * Transforms the Fund domain model into different UI representations:
 * - toRow: For table display (with sorting/filtering)
 * - toFormData: For form editing (only editable fields)
 *
 * This centralizes field extraction logic and makes transformations reusable
 * across different parts of the application.
 */
export const FundPresenter = {
  /**
   * Transform domain Fund to UI row data for table display
   * Extracts display fields and adds UI-specific properties
   */
  toRow(fund: Fund): FundRow {
    return {
      rowId: crypto.randomUUID(),
      fundIdentifier: fund.fund_identifier,
      fundName: fund.name,
      id: fund.id,
    };
  },

  /**
   * Transform domain Fund to form data for editing
   * Extracts only the fields that users can edit
   * Used for both initial form setup and resetting the form
   */
  toFormData(fund: Fund): FundFormData {
    return {
      fund_identifier: fund.fund_identifier,
      name: fund.name,
    };
  },
};
