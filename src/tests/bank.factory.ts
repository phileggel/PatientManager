import type {
  BankAccount,
  BankEntry,
  DirectPaymentProcedureCandidate,
  FundGroupCandidate,
} from "@/bindings";

export function makeBankAccount(overrides?: Partial<BankAccount>): BankAccount {
  return {
    id: "account-1",
    name: "Main account",
    iban: null,
    ...overrides,
  };
}

export function makeBankEntry(overrides?: Partial<BankEntry>): BankEntry {
  return {
    id: "entry-1",
    transfer_date: "2026-01-15",
    amount: 150000,
    transfer_type: "FUND_WIRE",
    bank_account: makeBankAccount(),
    ...overrides,
  };
}

/** A procedure a direct payment can take, waiting for a check. */
export function makeDirectPaymentCandidate(
  overrides?: Partial<DirectPaymentProcedureCandidate>,
): DirectPaymentProcedureCandidate {
  return {
    procedure_id: "proc-1",
    patient_id: "pat-1",
    fund_id: null,
    procedure_type_id: "type-1",
    procedure_date: "2026-03-10",
    billed_amount: 50000,
    payment_method: "CHECK",
    awaits_direct_payment: true,
    ...overrides,
  };
}

export function makeFundGroupCandidate(
  overrides?: Partial<FundGroupCandidate>,
): FundGroupCandidate {
  return {
    group_id: "g1",
    fund_id: "f1",
    payment_date: "2026-03-10",
    total_amount: 150000,
    ...overrides,
  };
}
