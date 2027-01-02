import type { BankEntry, ReadPaymentMethod } from "@/bindings";

/** #642 — the two pages a bank entry received is listed on. */
export type BankEntryKind = "direct" | "fund";

/** #712 — what a new fund wire settles: existing groups, or a fund's open procedures (BSM-056). */
export type FundWireScope = "groups" | "procedures";

/** The i18n key of each method a procedure is read with (PRO-334), as its own page names it. */
export const READ_METHOD_KEYS: Record<ReadPaymentMethod, string> = {
  FUND: "procedure:form.payment.fund",
  CHECK: "procedure:form.payment.check",
  BANK_CARD: "procedure:form.payment.card",
  CASH: "procedure:form.payment.cash",
  BANK_TRANSFER: "procedure:form.payment.transfer",
};

/** #642 — the i18n key naming a direct payment's method; none for a wire. */
export function paymentMethodKey(type: BankEntry["transfer_type"]): string | null {
  switch (type) {
    case "PATIENT_CHECK":
      return "transfer.type_check";
    case "PATIENT_CREDIT_CARD":
      return "transfer.type_credit_card";
    case "PATIENT_CASH":
      return "transfer.type_cash";
    default:
      return null;
  }
}
