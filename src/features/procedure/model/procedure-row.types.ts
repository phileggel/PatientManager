import type {
  AwaitedFrom,
  Fund,
  Patient,
  Procedure,
  ProcedureActions,
  ProcedureType,
  ReadPayment,
} from "@/bindings";

export interface ProcedureRow {
  // Ui metadata
  rowId: string; // Unique identifier for the row in the UI
  isDraft: boolean; // Indicates if the row is newly created and not yet saved
  draftPeriod: string | null; // Period (YYYY-MM) this draft belongs to, for filtering purposes

  // Patient data
  patientId: string | null; // Database ID of the patient
  patientName: string | null;
  ssn: string | null;

  // Fund data
  fundId: string | null; // Database ID of the fund
  fundIdentifier: string | null;
  fundName: string | null;

  // Procedure data
  procedureTypeId: string | null; // Database ID of the Procedure type
  procedureName: string | null;
  procedureDate: string | null;
  billedAmount: number;

  // Payment data (readonly)
  // PRO-334 — how it was paid and when, or how it is to be paid.
  payment: ReadPayment;
  // PRO-361 — a cash payment pays it, and no other procedure.
  isPaidByOwnCash: boolean;
  // Stage 1 — fund-document payment date (set by fund-payment-* reconciliation flows).
  fundReconciliationDate: string | null;
  // PRO-331 — what is still awaited, in euros.
  awaitedAmount: number;
  status: string | null;

  // PRO-310 — as the backend judged it. Emphasis only.
  isOverdue: boolean;

  // PRO-340 — the day its awaited amount was written off, null when it was not.
  writtenOffOn: string | null;

  // PRO-332 — whom the awaited amount is awaited from, shown on the unpaid list.
  awaitedFrom: AwaitedFrom;

  // What may be done with it, as the backend judged it.
  actions: ProcedureActions;

  // The procedure as it is recorded, for the windows it opens.
  procedure: Procedure;

  // Procedure database ID
  id?: string;
}

/** Returns true if the procedure is a source that has been overpaid (REF-160). */
export function isOverpaidStatus(status: string | null): boolean {
  return status === "OVERPAID";
}

/** Returns true if the procedure is the mirror refund procedure (REF-090). */
export function isOverpaymentRefundStatus(status: string | null): boolean {
  return status === "OVERPAYMENT_REFUND";
}

/**
 * Reference data for populating ProcedureRow
 */
export interface ProcedureRowReferenceData {
  patients: Patient[];
  funds: Fund[];
  procedureTypes: ProcedureType[];
}
