import { describe, expect, it } from "vitest";
import type { BankEntryType, ProcedureStatus } from "@/bindings";
import { blockingStatusKey, holdText } from "./blockedMonthPresenter";

const date = (iso: string) => `d:${iso}`;
const amount = (value: number) => `a:${value}`;

describe("blockingStatusKey (EXI-163)", () => {
  it.each<[ProcedureStatus, string]>([
    ["FUND_PAID", "procedure:status.paid"],
    ["DIRECTLY_PAID", "procedure:status.paid"],
    ["IMPORT_FUND_PAID", "procedure:status.paid"],
    ["IMPORT_DIRECTLY_PAID", "procedure:status.paid"],
    ["OVERPAID", "procedure:status.overpaid"],
    ["CREATED", "procedure:status.created"],
  ])("names %s as the list's badge does", (status, key) => {
    expect(blockingStatusKey(status)).toBe(key);
  });
});

describe("holdText (EXI-164)", () => {
  it.each<[BankEntryType, string, string]>([
    ["FUND_WIRE", "fund_wire", "fund_wires"],
    ["FUND_OUTGOING_WIRE", "fund_wire", "fund_wires"],
    ["PATIENT_CHECK", "check", "direct_payments"],
    ["PATIENT_CREDIT_CARD", "card", "direct_payments"],
    ["PATIENT_CASH", "cash", "direct_payments"],
  ])("names a %s entry and its page", (entry_type, key, page) => {
    const hold = { kind: "BankEntry", date: "2026-03-02", amount: 412_300, entry_type } as const;

    expect(holdText(hold, date, amount)).toEqual({
      key: `excel-import:blocked.hold.${key}`,
      params: { date: "d:2026-03-02", amount: "a:412300" },
      pageKey: `common:nav.${page}`,
      otherMonthProcedures: 0,
    });
  });

  it("shows a dash for a refund's patient with no name and a fund that is gone", () => {
    const refund = {
      kind: "OtherRefund",
      date: "2026-03-20",
      amount: -60_000,
      patient_name: null,
    } as const;
    const payment = {
      kind: "FundPayment",
      date: "2026-02-27",
      amount: 412_300,
      fund_name: null,
      other_month_procedures: 5,
    } as const;

    expect(holdText(refund, date, amount).params.patient).toBe("—");
    expect(holdText(payment, date, amount)).toMatchObject({
      params: { fund: "—" },
      otherMonthProcedures: 5,
    });
  });
});
