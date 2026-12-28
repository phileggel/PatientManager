import type {
  Fund,
  Patient,
  PatientDuplicatesError,
  PatientError,
  ProcedureOrchestrationError,
  ProcedureType,
} from "@/bindings";
import type { PatientFormData, PatientRow } from "./types";

/** Rust's two ways of saying the name is missing: shown under the name field, not as a toast. */
export function isNameMissing(err: PatientError | PatientDuplicatesError): boolean {
  return err.code === "NameEmpty" || err.code === "NonAnonymousRequiresName";
}

/**
 * The message to show under the SSN field when another patient holds the SSN
 * (PAT-015), or null for any other error. The error carries that patient's id
 * only: its name is found among `patients`.
 */
export function ssnAlreadyUsedMessage(
  err: PatientError | PatientDuplicatesError,
  patients: Patient[],
): { key: string; params?: Record<string, string | number> } | null {
  if (err.code !== "SsnAlreadyUsed") return null;
  const name = patients.find((patient) => patient.id === err.patient_id)?.name;
  return name
    ? { key: "patient:errors.ssn_already_used", params: { name } }
    : { key: "patient:errors.ssn_already_used_unnamed" };
}

/**
 * Layer 3 of the F27 typed-error pipeline: pure code → i18n key mapping.
 * Returns `{ key, params }`; the caller (Layer 4) calls `t(key, params)`
 * to translate. The presenter has no runtime dependency on i18next, so it
 * is trivially unit-testable.
 *
 * Exhaustive switch — every PatientError variant has an entry.
 */
export function formatPatientError(err: PatientError): {
  key: string;
  params?: Record<string, string | number>;
} {
  switch (err.code) {
    case "NameEmpty":
      return { key: "patient:errors.name_empty" };
    case "NonAnonymousRequiresName":
      return { key: "patient:errors.non_anonymous_requires_name" };
    case "InvalidSsn":
      return { key: "patient:errors.invalid_ssn" };
    case "SsnAlreadyUsed":
      return { key: "patient:errors.ssn_already_used_unnamed" };
    case "PatientNotFound":
      return { key: "patient:errors.patient_not_found" };
    case "DatabaseError":
      return { key: "patient:errors.database_error" };
  }
}

/**
 * A creation's refusal: the patient's own, or the generic failure. The use case's other codes
 * are its merges'; the one that asks (PAT-021) is a question, answered before.
 */
export function formatPatientCreationError(
  err: PatientDuplicatesError,
): ReturnType<typeof formatPatientError> {
  switch (err.code) {
    case "NameEmpty":
    case "NonAnonymousRequiresName":
    case "InvalidSsn":
    case "SsnAlreadyUsed":
      return formatPatientError(err);
    default:
      return { key: "patient:errors.database_error" };
  }
}

/**
 * The patient deletion's refusal (PRO-296), or the generic failure:
 * `delete_patient` raises no other code of the use case's union.
 */
export function formatPatientDeletionError(err: ProcedureOrchestrationError): {
  key: string;
  params?: Record<string, string | number>;
} {
  if (err.code === "PatientInUse") {
    return { key: "patient:errors.in_use", params: { count: err.procedure_count } };
  }
  return { key: "patient:errors.database_error" };
}

/**
 * PatientPresenter - UI Projection of Patient Domain Object
 *
 * Transforms the Patient domain model into different UI representations:
 * - toRow: For table display (with sorting/filtering)
 * - toFormData: For form editing (only editable fields)
 *
 * This centralizes field extraction logic and makes transformations reusable
 * across different parts of the application.
 */
export const PatientPresenter = {
  /**
   * Transform domain Patient to UI row data for table display
   * Extracts display fields and adds UI-specific properties
   */
  toRow(patient: Patient, funds?: Fund[]): PatientRow {
    let latestFund: string | null = patient.latest_fund ?? null;
    if (latestFund && funds) {
      const fund = funds.find((f) => f.id === latestFund);
      if (fund) {
        latestFund = `${fund.fund_identifier} (${fund.name})`;
      }
    }
    return {
      rowId: crypto.randomUUID(),
      id: patient.id,
      name: patient.name ?? null,
      ssn: patient.ssn ?? null,
      latestFund,
      latestDate: patient.latest_date ?? null,
      isAnonymous: patient.is_anonymous,
    };
  },

  resolveLatestProcedureTypeName(patient: Patient, procedureTypes: ProcedureType[]): string | null {
    if (!patient.latest_procedure_type) return null;
    return procedureTypes.find((pt) => pt.id === patient.latest_procedure_type)?.name ?? null;
  },

  /**
   * Transform domain Patient to form data for editing
   * Extracts only the fields that users can edit
   * Used for both initial form setup and resetting the form
   */
  toFormData(patient: Patient): PatientFormData {
    return {
      name: patient.name || "",
      ssn: patient.ssn || "",
    };
  },
};
