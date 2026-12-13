import type {
  AwaitedFrom,
  Fund,
  Patient,
  Procedure,
  ProcedureStatus,
  ProcedureType,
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
  paymentMethod: string | null; // NONE | CASH | CHECK | BANK_CARD | BANK_TRANSFER
  // Stage 1 — fund-document payment date (set by fund-payment-* reconciliation flows).
  fundReconciliationDate: string | null;
  // Stage 2 — bank-side confirmed payment date.
  confirmedPaymentDate: string | null;
  paidAmount: number | null;
  awaitedAmount: number | null;
  status: string | null;

  // PRO-310 — derived UI flag: true when this CREATED procedure predates the
  // global reconciliation high-water mark. Emphasis only; never persisted.
  isOverdue: boolean;

  // PRO-340 — the day its awaited amount was written off, null when it was not.
  writtenOffOn: string | null;

  // #494 — PRO-332: whom the awaited amount is awaited from, on the unpaid list only.
  awaitedFrom?: AwaitedFrom;

  // Procedure database ID
  id?: string;
}

// Statuses where payment has occurred. Used to fall back to billedAmount when
// paid_amount is null on a paid procedure.
const PAID_STATUSES = new Set<ProcedureStatus>([
  "RECONCILED",
  "FUND_PAID",
  "DIRECTLY_PAID",
  "IMPORT_DIRECTLY_PAID",
  "IMPORT_FUND_PAID",
]);

/** Returns true if payment has occurred for this procedure status. */
export function isPaidStatus(status: string | null): boolean {
  return status != null && PAID_STATUSES.has(status as ProcedureStatus);
}

// PRO-330 — statuses on which an amount may still be awaited.
// NOTE: must stay in sync with `ProcedureStatus::is_unpaid` in the backend.
const UNPAID_STATUSES = new Set([
  "NONE",
  "CREATED",
  "PARTIALLY_RECONCILED",
  "PARTIALLY_FUND_PAID",
  "IMPORT_FUND_PAID",
  "IMPORT_DIRECTLY_PAID",
]);

/** PRO-331 — what is still awaited on the row, in euros: billed minus paid, never negative. */
export function awaitedOf(row: ProcedureRow): number {
  return Math.max(0, row.billedAmount - (row.paidAmount ?? 0));
}

/** PRO-340 — the row can be written off: an unpaid status, an amount awaited, not written off. */
export function canWriteOff(row: ProcedureRow): boolean {
  return (
    row.writtenOffOn == null && UNPAID_STATUSES.has(row.status ?? "NONE") && awaitedOf(row) > 0
  );
}

const BLOCKING_STATUSES = new Set([
  "RECONCILED",
  "PARTIALLY_RECONCILED",
  "FUND_PAID",
  "PARTIALLY_FUND_PAID",
  "DIRECTLY_PAID",
  "OVERPAID",
  "OVERPAYMENT_REFUND",
]);

/**
 * Returns true if the procedure status prevents deletion and editing.
 * These procedures are linked to a payment group or bank transaction.
 */
export function isBlockingStatus(status: string | null): boolean {
  return status != null && BLOCKING_STATUSES.has(status);
}

const PAID_BY_FUND_STATUSES = new Set<ProcedureStatus>([
  "FUND_PAID",
  "PARTIALLY_FUND_PAID",
  "IMPORT_FUND_PAID",
]);

/** True if a fund paid the procedure: its refund is offered (REF-010), the backend judges it. */
export function isRefundOffered(procedure: Procedure): boolean {
  return procedure.billed_amount >= 0 && PAID_BY_FUND_STATUSES.has(procedure.payment_status);
}

const IN_A_FUND_PAYMENT_STATUSES = new Set<ProcedureStatus>([
  "RECONCILED",
  "PARTIALLY_RECONCILED",
  "FUND_PAID",
  "PARTIALLY_FUND_PAID",
]);

/** True for a negative line of a fund payment: its link is offered (REF-250), the backend judges it. */
export function isLinkOffered(procedure: Procedure): boolean {
  return procedure.billed_amount < 0 && IN_A_FUND_PAYMENT_STATUSES.has(procedure.payment_status);
}

/** Returns true if the procedure is a source that has been overpaid (REF-160). */
export function isOverpaidStatus(status: string | null): boolean {
  return status === "OVERPAID";
}

/** Returns true if the procedure is the mirror refund procedure (REF-090). */
export function isOverpaymentRefundStatus(status: string | null): boolean {
  return status === "OVERPAYMENT_REFUND";
}

// PRO-310 — statuses that count as fund-reconciled for the overdue high-water
// mark. Direct payments (`DIRECTLY_PAID`, `IMPORT_DIRECTLY_PAID`) and the
// overpayment end-states (`OVERPAID`, `OVERPAYMENT_REFUND`) are deliberately
// excluded — they do not define the normal fund-payment frontier.
const FUND_RECONCILED_STATUSES = new Set<ProcedureStatus>([
  "RECONCILED",
  "PARTIALLY_RECONCILED",
  "FUND_PAID",
  "PARTIALLY_FUND_PAID",
  "IMPORT_FUND_PAID",
]);

/** Returns true if the procedure has been fund-reconciled (PRO-310). */
export function isFundReconciledStatus(status: string | null): boolean {
  return status != null && FUND_RECONCILED_STATUSES.has(status as ProcedureStatus);
}

/**
 * Reference data for populating ProcedureRow
 */
export interface ProcedureRowReferenceData {
  patients: Patient[];
  funds: Fund[];
  procedureTypes: ProcedureType[];
}
