import type { BankEntryType, ProcedureHold, ProcedureStatus } from "@/bindings";

/** The status of a blocking procedure, named as the procedure list's badge does. */
export function blockingStatusKey(status: ProcedureStatus): string {
  switch (status) {
    case "DIRECTLY_PAID":
    case "FUND_PAID":
    case "IMPORT_DIRECTLY_PAID":
    case "IMPORT_FUND_PAID":
      return "procedure:status.paid";
    default:
      return `procedure:status.${status.toLowerCase()}`;
  }
}

/** A bank entry: what it is called, and the page that lists it. */
function bankEntryKeys(type: BankEntryType): { key: string; pageKey: string } {
  switch (type) {
    case "FUND_WIRE":
    case "FUND_OUTGOING_WIRE":
      return { key: "excel-import:blocked.hold.fund_wire", pageKey: "common:nav.fund_wires" };
    case "PATIENT_CHECK":
      return { key: "excel-import:blocked.hold.check", pageKey: "common:nav.direct_payments" };
    case "PATIENT_CREDIT_CARD":
      return { key: "excel-import:blocked.hold.card", pageKey: "common:nav.direct_payments" };
    case "PATIENT_CASH":
      return { key: "excel-import:blocked.hold.cash", pageKey: "common:nav.direct_payments" };
  }
}

interface HoldText {
  /** Names the thing to undo, with its date and amount. */
  key: string;
  params: Record<string, string>;
  /** The page it is undone on. */
  pageKey: string;
  /** EXI-167 — how many procedures of other months its removal sends back to reconcile. */
  otherMonthProcedures: number;
}

/** EXI-164 — what to undo, and where; the caller translates. */
export function holdText(
  hold: ProcedureHold,
  formatDate: (iso: string) => string,
  formatAmount: (amount: number) => string,
): HoldText {
  const date = formatDate(hold.date);
  switch (hold.kind) {
    case "OtherRefund":
      return {
        key: "excel-import:blocked.hold.other_refund",
        params: { date, patient: hold.patient_name ?? "—", amount: formatAmount(hold.amount) },
        pageKey: "common:nav.procedures",
        otherMonthProcedures: 0,
      };
    case "Refund":
      return {
        key: "excel-import:blocked.hold.refund",
        params: { date, amount: formatAmount(hold.amount) },
        pageKey: "common:nav.procedures",
        otherMonthProcedures: 0,
      };
    case "WriteOff":
      return {
        key: "excel-import:blocked.hold.write_off",
        params: { date },
        pageKey: "common:nav.procedures",
        otherMonthProcedures: 0,
      };
    case "BankEntry":
      return {
        ...bankEntryKeys(hold.entry_type),
        params: { date, amount: formatAmount(hold.amount) },
        otherMonthProcedures: 0,
      };
    case "FundPayment":
      return {
        key: "excel-import:blocked.hold.fund_payment",
        params: { date, fund: hold.fund_name ?? "—", amount: formatAmount(hold.amount) },
        pageKey: "common:nav.fund_payment",
        otherMonthProcedures: hold.other_month_procedures,
      };
  }
}
