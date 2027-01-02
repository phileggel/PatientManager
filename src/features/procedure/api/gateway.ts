/**
 * Procedure Feature Gateway
 *
 * Single gateway for all procedure feature operations, maintaining feature isolation.
 *
 * All domain types come from @/bindings.ts (Specta-generated from Rust).
 * All operations call Tauri commands directly via the commands object.
 *
 * Per F27: gateway is a pass-through that converts the Specta `Result<T, string>`
 * wire shape into the project-wide `ServiceResult<T>` envelope. No throwing —
 * callers branch on `result.success` and present typed errors via i18n.
 */

import {
  commands,
  type ExpectedPaymentMethod,
  type ListedProcedure,
  type Patient,
  type PatientDuplicatesError,
  type Procedure,
  type ProcedureEdit,
  type ProcedureError,
  type ProcedureOrchestrationError,
  type ProcedureStatistics,
  type RawProcedure,
} from "@/bindings";
import type { ServiceResult } from "@/types/api";

// ============================================
// Procedure CRUD Operations
// ============================================
//
// Per F27: pure pass-through of the typed `ProcedureOrchestrationError` wire
// shape into the `ServiceResult` envelope. No throwing — callers branch on
// `result.success` and translate via `formatProcedureOrchestrationError`.

/** PRO-170, PRO-310 — every procedure, by date, each with its overdue mark. */
export async function readAllProcedures(): Promise<
  ServiceResult<ListedProcedure[], ProcedureOrchestrationError>
> {
  const result = await commands.readAllProcedures();
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}

/** PRO-060 — the statistics of the procedures given. */
export async function getProcedureStatistics(
  ids: string[],
): Promise<ServiceResult<ProcedureStatistics, ProcedureOrchestrationError>> {
  const result = await commands.getProcedureStatistics(ids);
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}

/** PRO-330 to PRO-333 — the unpaid procedures from one `YYYY-MM` month to another. */
export async function getUnpaidProcedures(
  fromMonth: string,
  toMonth: string,
): Promise<ServiceResult<ListedProcedure[], ProcedureOrchestrationError>> {
  const result = await commands.getUnpaidProcedures(fromMonth, toMonth);
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}

/** PRO-340 — writes off a procedure's awaited amount, dated today. */
export async function writeOffProcedure(
  id: string,
): Promise<ServiceResult<Procedure, ProcedureError>> {
  const result = await commands.writeOffProcedure(id);
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}

/** PRO-341 — undoes a procedure's write-off. */
export async function undoProcedureWriteOff(
  id: string,
): Promise<ServiceResult<Procedure, ProcedureError>> {
  const result = await commands.undoProcedureWriteOff(id);
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}

/** PRO-344 — the written-off procedures, whatever their date. */
export async function getWrittenOffProcedures(): Promise<
  ServiceResult<ListedProcedure[], ProcedureError>
> {
  const result = await commands.getWrittenOffProcedures();
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}

/**
 * Add a new procedure
 */
export async function addProcedure(
  patientId: string,
  fundId: string | null,
  procedureTypeId: string,
  procedureDate: string,
  billedAmount: number | null,
  expectedPaymentMethod: ExpectedPaymentMethod,
  /** The user adds a second procedure of the patient on that day knowingly (PRO-350). */
  isConfirmed: boolean,
): Promise<ServiceResult<Procedure, ProcedureOrchestrationError>> {
  const result = await commands.addProcedure({
    patient_id: patientId,
    fund_id: fundId,
    procedure_type_id: procedureTypeId,
    procedure_date: procedureDate,
    billed_amount: billedAmount,
    expected_payment_method: expectedPaymentMethod,
    is_confirmed: isConfirmed,
  });
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}

/**
 * Update an existing procedure
 */
export async function updateProcedure(
  procedure: RawProcedure,
): Promise<ServiceResult<ProcedureEdit, ProcedureOrchestrationError>> {
  const result = await commands.updateProcedure(procedure);
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}

/** PRO-257 — an edit saved with the payment of its procedure, by check or by card. */
export async function updateAndPayProcedure(
  procedure: RawProcedure,
  paymentDate: string,
): Promise<ServiceResult<true, ProcedureOrchestrationError>> {
  const result = await commands.updateAndPayProcedure(procedure, paymentDate);
  if (result.status === "ok") return { success: true, data: true };
  return { success: false, error: result.error };
}

/**
 * Delete a procedure
 */
export async function deleteProcedure(
  id: string,
): Promise<ServiceResult<void, ProcedureOrchestrationError>> {
  const result = await commands.deleteProcedure(id);
  if (result.status === "ok") {
    return { success: true, data: undefined };
  }
  return { success: false, error: result.error };
}

// ============================================
// Reference Data Operations (for autocomplete)
// ============================================

/**
 * Create a new patient
 */
export async function createNewPatient(
  name: string | null,
  ssn: string | null,
  /** The user was shown those recorded under that name or a close one (PAT-021). */
  isConfirmed: boolean,
): Promise<ServiceResult<Patient, PatientDuplicatesError>> {
  const result = await commands.addPatient(name, ssn, isConfirmed);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  return { success: false, error: result.error };
}

/** PAT-026 — the recorded patient chosen instead: the SSN typed is recorded if it has none. */
export async function chooseRecordedPatient(
  patientId: string,
  typedSsn: string | null,
): Promise<ServiceResult<Patient, PatientDuplicatesError>> {
  const result = await commands.chooseRecordedPatient(patientId, typedSsn);
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}
