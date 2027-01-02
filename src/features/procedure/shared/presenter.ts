import type {
  ExpectedPaymentMethod,
  Patient,
  PatientDuplicatesError,
  Procedure,
  ProcedureInvalidReason,
  ProcedureOrchestrationError,
  ProcedureStatus,
  RawProcedure,
  ReadPaymentMethod,
} from "@/bindings";
import type { FormMessage } from "../hooks/useCreateEntityForm";

/** What each payment method is called, in the namespace `procedure`. */
export const PAYMENT_METHOD_KEYS: Record<ReadPaymentMethod, string> = {
  FUND: "form.payment.fund",
  CHECK: "form.payment.check",
  BANK_CARD: "form.payment.card",
  CASH: "form.payment.cash",
  BANK_TRANSFER: "form.payment.transfer",
};

/** The methods a procedure can be expected to be paid by, in the order the user reads them. */
export const EXPECTED_PAYMENT_METHODS: ExpectedPaymentMethod[] = [
  "FUND",
  "CHECK",
  "BANK_CARD",
  "CASH",
];

/** What the save of a form does to the procedure's own cash payment (PRO-361). */
interface CashPaymentForm {
  method: ExpectedPaymentMethod;
  /** In euros; null while the field holds no number. */
  amount: number | null;
  /** The procedure as it is recorded; none while adding one. */
  recorded?: {
    status: ProcedureStatus;
    procedureDate: string;
    isPaidByOwnCash: boolean;
    paidOn: string | null;
  };
}

/** PRC-040 to PRC-043 — the line to show under the methods, or null for none. */
export function cashPaymentNote({
  method,
  amount,
  recorded,
}: CashPaymentForm): { key: string; paidOn?: string } | null {
  const hasAmount = amount !== null && amount > 0;
  if (!recorded?.isPaidByOwnCash) {
    const isPaidOnSave = method === "CASH" && hasAmount;
    const isWaiting = !recorded || recorded.status === "CREATED";
    return isPaidOnSave && isWaiting ? { key: "form.cash_payment.with_procedure" } : null;
  }
  if (method !== "CASH") return { key: "form.cash_payment.removed_and_waits" };
  if (amount === null) return null;
  if (!hasAmount) return { key: "form.cash_payment.removed" };
  if (recorded.paidOn && recorded.paidOn !== recorded.procedureDate) {
    return { key: "form.cash_payment.paid_on", paidOn: recorded.paidOn };
  }
  return { key: "form.cash_payment.with_procedure" };
}

/** A payment the user records from its procedure, by check or by card. */
export type RecordedMethod = Extract<ExpectedPaymentMethod, "CHECK" | "BANK_CARD">;

/**
 * PRC-038 — the method of the payment that can be recorded from a procedure, or null when none
 * can: the method and the amount are those shown, in its window or in its row.
 */
export function recordablePayment(
  status: ProcedureStatus | null | undefined,
  method: ExpectedPaymentMethod,
  amount: number | null,
): RecordedMethod | null {
  const isMethod = method === "CHECK" || method === "BANK_CARD";
  return status === "CREATED" && isMethod && amount !== null && amount > 0 ? method : null;
}

/** The edit that changes nothing of a recorded procedure. */
export function toRawProcedure(procedure: Procedure): RawProcedure {
  return {
    id: procedure.id ?? "",
    patient_id: procedure.patient_id,
    fund_id: procedure.fund_id,
    procedure_type_id: procedure.procedure_type_id,
    procedure_date: procedure.procedure_date,
    billed_amount: procedure.billed_amount,
    expected_payment_method: procedure.expected_payment_method,
  };
}

/** The procedure form's fields a refusal can name (PRO-120, PRO-125). */
export type ProcedureFormField =
  "patientId" | "procedureTypeId" | "procedureDate" | "billedAmount" | "paymentDate";

const FIELD_ERROR_KEYS: Record<ProcedureInvalidReason, [ProcedureFormField, string]> = {
  PatientIdEmpty: ["patientId", "procedure:form_errors.patient_missing"],
  ProcedureTypeIdEmpty: ["procedureTypeId", "procedure:form_errors.procedure_type_missing"],
  ProcedureDateEmpty: ["procedureDate", "procedure:form_errors.procedure_date_missing"],
  ProcedureDateInvalid: ["procedureDate", "procedure:form_errors.date_invalid"],
  BilledAmountEmpty: ["billedAmount", "common:field.amount_invalid"],
  PaymentDateEmpty: ["paymentDate", "procedure:form_errors.payment_date_missing"],
  PaymentDateInvalid: ["paymentDate", "procedure:form_errors.date_invalid"],
};

/**
 * The i18n key to show under each field the backend refused (PRO-120), or
 * null when the error is not about the form's fields (it then goes to a toast).
 */
export function procedureFieldErrorKeys(
  err: ProcedureOrchestrationError,
): Partial<Record<ProcedureFormField, string>> | null {
  if (err.code !== "ProcedureInvalid") return null;
  return Object.fromEntries(err.reasons.map((reason) => FIELD_ERROR_KEYS[reason]));
}

/**
 * What the new-patient form shows of a refusal (TODO-026): a message under the field it
 * names, or `submit`, for the form itself (F30). The error of an SSN already used carries
 * the id of who holds it (PAT-015): the name is found among `patients`.
 */
export function newPatientMessages(
  err: PatientDuplicatesError,
  patients: Patient[],
): Record<string, FormMessage> {
  switch (err.code) {
    case "NameEmpty":
      return { name: { key: "procedure:form_errors.patient_name_missing" } };
    case "SsnAlreadyUsed": {
      const name = patients.find((patient) => patient.id === err.patient_id)?.name;
      return {
        ssn: name
          ? { key: "patient:errors.ssn_already_used", params: { name } }
          : { key: "patient:errors.ssn_already_used_unnamed" },
      };
    }
    case "InvalidSsn":
      return { submit: { key: "patient:errors.invalid_ssn" } };
    case "NonAnonymousRequiresName":
      return { submit: { key: "patient:errors.non_anonymous_requires_name" } };
    case "PatientNotFound":
      return { submit: { key: "patient:errors.patient_not_found" } };
    // The database, or a code that is not for this form: a merge's, or PAT-021's question.
    default:
      return { submit: { key: "patient:errors.database_error" } };
  }
}

/**
 * Layer 3 of the F27 typed-error pipeline for the procedure-orchestration use
 * case. Pure `code → { key, params }` mapping over the untagged composite
 * (`ProcedureError | ProcedureOrchestrationTask`); the caller (Layer 4) calls
 * `t(key, params)`. No runtime dependency on i18next.
 *
 * Exhaustive over the whole union — variants the 8 orchestration commands
 * cannot currently raise (ProcedureType / Refund invariants) still map to keys
 * so the switch stays total and future surfaces remain typed.
 */
export function formatProcedureOrchestrationError(err: ProcedureOrchestrationError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    // --- ProcedureOrchestrationTask (use-case guards) ---
    case "PatientNotFound":
      return { key: "procedure:errors.patient_not_found", params: { id: err.patient_id } };
    case "FundNotFound":
      return { key: "procedure:errors.fund_not_found", params: { id: err.fund_id } };
    case "ProcedureDeleteBlocked":
      return { key: "procedure:errors.delete_blocked" };
    case "ProcedureEditTypeOnly":
      return { key: "procedure:errors.edit_type_only" };
    case "ExpectedPaymentMethodNotEditable":
      return { key: "procedure:errors.expected_payment_method_not_editable" };
    case "RefundProcedureNotEditable":
      return { key: "procedure:errors.refund_not_editable" };
    // The window that adds asks its question instead (PRO-350).
    case "DayAlreadyHasProcedure":
    // Said under its fields (`procedureFieldErrorKeys`).
    case "ProcedureInvalid":
    // Reached only by the deletions (R24, PRO-291, PRO-296).
    case "ProcedureTypeInUse":
    case "FundInUse":
    case "PatientInUse":
      return { key: "procedure:errors.database_error" };
    // --- ProcedureError (BC) ---
    case "ProcedureNotFound":
      return { key: "procedure:errors.procedure_not_found", params: { id: err.procedure_id } };
    case "PaymentMethodNotRecordable":
      return { key: "procedure:errors.payment_method_not_recordable" };
    case "PaymentAmountNotPositive":
      return { key: "procedure:errors.payment_amount_not_positive" };
    case "ProcedureStatusNotCreated":
      return { key: "procedure:errors.already_paid" };
    case "ProcedureTypeNameEmpty":
      return { key: "procedure:errors.procedure_type_name_empty" };
    case "DefaultAmountNegative":
      return { key: "procedure:errors.default_amount_negative" };
    case "ProcedureTypeNotFound":
      return {
        key: "procedure:errors.procedure_type_not_found",
        params: { id: err.procedure_type_id },
      };
    case "ProcedureTypeNameDuplicate":
      return { key: "procedure:errors.procedure_type_name_duplicate" };
    case "ReservedTypeNotMutable":
      return { key: "procedure:errors.reserved_type_not_mutable" };
    case "RefundReasonTooLong":
      return { key: "procedure:errors.refund_reason_too_long" };
    case "InvalidRefundDateFormat":
      return { key: "procedure:errors.invalid_refund_date_format" };
    // --- shared infra; a fund's wire's refusal (BSM-037A) is not raised here ---
    case "UnpaidPeriodInvalid":
      return { key: "procedure:errors.unpaid_period_invalid" };
    case "ProcedureAlreadyWrittenOff":
      return { key: "procedure:errors.already_written_off" };
    case "ProcedureAwaitsNothing":
      return { key: "procedure:errors.awaits_nothing" };
    case "ProcedureNotWrittenOff":
      return { key: "procedure:errors.not_written_off" };
    case "ProcedureStatusNotReconciled":
    case "DatabaseError":
      return { key: "procedure:errors.database_error" };
  }
}
