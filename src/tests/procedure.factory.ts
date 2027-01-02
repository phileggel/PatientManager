import type { ListedProcedure, Procedure, ProcedureActions, ProcedureType } from "@/bindings";
import type { ProcedureRow } from "@/features/procedure/model/procedure-row.types";

export function makeProcedureType(overrides?: Partial<ProcedureType>): ProcedureType {
  return {
    id: "procedure-type-1",
    name: "Consultation",
    default_amount: 25000,
    category: null,
    ...overrides,
  };
}

export function makeProcedure(overrides?: Partial<Procedure>): Procedure {
  return {
    id: "procedure-1",
    patient_id: "patient-1",
    fund_id: "fund-1",
    procedure_type_id: "procedure-type-1",
    procedure_date: "2026-01-15",
    billed_amount: 50000,
    payment_method: "NONE",
    payment_status: "CREATED",
    fund_reconciliation_date: "", // backend uses "" (not null) for "no Stage 1 date yet"
    confirmed_payment_date: "", // backend uses "" (not null) to represent "no confirmed date"
    paid_amount: null,
    written_off_on: null,
    expected_payment_method: "FUND",
    ...overrides,
  };
}

/** What the backend lets one do with a `CREATED` procedure. */
export function makeActions(overrides?: Partial<ProcedureActions>): ProcedureActions {
  return {
    can_edit: true,
    can_delete: true,
    can_refund: false,
    can_link: false,
    can_write_off: true,
    can_change_expected_payment_method: true,
    ...overrides,
  };
}

export function makeListedProcedure(
  procedure: Procedure = makeProcedure(),
  overrides?: Partial<Omit<ListedProcedure, "procedure">>,
): ListedProcedure {
  return {
    procedure,
    is_overdue: false,
    awaited_amount: 50000,
    awaited_from: { kind: "Fund", fund_id: "fund-1" },
    payment: { method: "FUND", date: null },
    is_paid_by_own_cash: false,
    actions: makeActions(),
    ...overrides,
  };
}

export function makeProcedureRow(overrides?: Partial<ProcedureRow>): ProcedureRow {
  return {
    rowId: "procedure-1",
    isDraft: false,
    draftPeriod: null,
    patientId: "patient-1",
    patientName: "Alice",
    ssn: null,
    fundId: "fund-1",
    fundIdentifier: "440",
    fundName: "CPAM",
    procedureTypeId: "procedure-type-1",
    procedureName: "Consultation",
    procedureDate: "2026-01-15",
    billedAmount: 50,
    payment: { method: "FUND", date: null },
    isPaidByOwnCash: false,
    fundReconciliationDate: null,
    awaitedAmount: 50,
    awaitedFrom: { kind: "Fund", fund_id: "fund-1" },
    actions: makeActions(),
    status: "CREATED",
    isOverdue: false,
    writtenOffOn: null,
    procedure: makeProcedure(),
    id: "procedure-1",
    ...overrides,
  };
}
