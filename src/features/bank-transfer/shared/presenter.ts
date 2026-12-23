import type { BankEntry } from "@/bindings";

/** #642 — the two pages a bank entry received is listed on. */
export type BankEntryKind = "direct" | "fund";

/** #712 — what a new fund wire settles: existing groups, or a fund's open procedures (BSM-056). */
export type FundWireScope = "groups" | "procedures";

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
