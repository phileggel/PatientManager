import type { ProcedureError, ProcedureOrchestrationError, ProcedureType } from "@/bindings";
import type { ProcedureTypeFormData, ProcedureTypeRow } from "./types";

/** The backend's refusal of the name: shown under the name field, not as a toast. */
export function isNameMissing(err: ProcedureError): boolean {
  return err.code === "ProcedureTypeNameEmpty";
}

/**
 * Layer 3 of the F27 typed-error pipeline: pure code → i18n key mapping.
 * Returns `{ key, params }`; the caller (Layer 4) calls `t(key, params)`
 * to translate. The presenter has no runtime dependency on i18next, so it
 * is trivially unit-testable.
 *
 * Exhaustive switch — every ProcedureError variant has an entry. Variants
 * unreachable from the procedure-type wire surface (Procedure aggregate
 * invariants, ProcedureRefund variants) still map to keys so future use-case
 * composites that surface them through this presenter remain typed.
 */
export function formatProcedureError(err: ProcedureError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    case "ProcedureInvalid":
      return { key: "procedure-type:errors.procedure_invalid" };
    case "ProcedureNotFound":
      return {
        key: "procedure-type:errors.procedure_not_found",
        params: { id: err.procedure_id },
      };
    case "ProcedureTypeNameEmpty":
      return { key: "procedure-type:errors.name_empty" };
    case "DefaultAmountNegative":
      return { key: "procedure-type:errors.default_amount_negative" };
    case "ProcedureTypeNotFound":
      return {
        key: "procedure-type:errors.not_found",
        params: { id: err.procedure_type_id },
      };
    case "ProcedureTypeNameDuplicate":
      return { key: "procedure-type:errors.name_duplicate" };
    case "ReservedTypeNotMutable":
      return { key: "procedure-type:errors.reserved_not_mutable" };
    case "RefundReasonTooLong":
      return { key: "procedure-type:errors.refund_reason_too_long" };
    case "InvalidRefundDateFormat":
      return { key: "procedure-type:errors.invalid_refund_date_format" };
    // Raised by a direct payment only (BSM-039).
    case "ProcedureStatusNotCreated":
    case "ProcedureStatusNotReconciled":
    // PRO-333 — a procedure read this feature never asks for.
    // PRO-340A, PRO-341A — a write-off this feature never asks for.
    case "ProcedureAlreadyWrittenOff":
    case "ProcedureAwaitsNothing":
    case "ProcedureNotWrittenOff":
    case "UnpaidPeriodInvalid":
    case "DatabaseError":
      return { key: "procedure-type:errors.database_error" };
  }
}

/**
 * The procedure type deletion's refusals (R6, R24), or the generic failure:
 * `delete_procedure_type` raises no other code of the use case's union.
 */
export function formatProcedureTypeDeletionError(err: ProcedureOrchestrationError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    case "ProcedureTypeInUse":
      return { key: "procedure-type:errors.in_use", params: { count: err.procedure_count } };
    case "ReservedTypeNotMutable":
      return { key: "procedure-type:errors.reserved_not_mutable" };
    default:
      return { key: "procedure-type:errors.database_error" };
  }
}

/**
 * ProcedureTypePresenter - UI Projection of ProcedureType Domain Object
 *
 * Transforms the ProcedureType domain model into different UI representations:
 * - toRow: For table display (with sorting/filtering)
 * - toFormData: For form editing (only editable fields)
 *
 * This centralizes field extraction logic and makes transformations reusable
 * across different parts of the application.
 */
export const ProcedureTypePresenter = {
  /**
   * Transform domain ProcedureType to UI row data for table display
   * Extracts display fields and adds UI-specific properties
   */
  toRow(procedureType: ProcedureType): ProcedureTypeRow {
    return {
      rowId: crypto.randomUUID(),
      id: procedureType.id,
      name: procedureType.name,
      // Kept in thousandths; consumers format via useFormatters().formatCurrency.
      defaultAmount: procedureType.default_amount ?? 0,
      category: procedureType.category ?? null,
    };
  },

  /**
   * Transform domain ProcedureType to form data for editing
   * Extracts only the fields that users can edit
   * Used for both initial form setup and resetting the form
   */
  toFormData(procedureType: ProcedureType): ProcedureTypeFormData {
    return {
      name: procedureType.name || "",
      defaultAmount: ((procedureType.default_amount ?? 0) / 1000).toString(),
      category: procedureType.category || "",
    };
  },

  /**
   * The reverse of `toFormData` for the amount: what the field holds, in
   * thousandths, or the key of the message when it holds no number.
   */
  toDefaultAmount(text: string): { thousandths: number } | { errorKey: string } {
    if (!text.trim()) return { errorKey: "procedure-type:form.amount_required" };
    const euros = Number(text);
    if (Number.isNaN(euros)) return { errorKey: "procedure-type:form.amount_invalid" };
    return { thousandths: Math.round(euros * 1000) };
  },
};
