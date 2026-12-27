import { describe, expect, it } from "vitest";
import { makeFund } from "@/tests/fund.factory";
import { makeFundPaymentGroup } from "@/tests/fund-payment.factory";
import { FundPaymentPresenter } from "./presenter";

describe("FundPaymentPresenter.toRow", () => {
  it("#733: a group a bank entry settles is received, one not settled is pending, a refund is refunded", () => {
    const received = makeFundPaymentGroup({ status: "BANK_PAID", is_locked: true });
    const pending = makeFundPaymentGroup({ status: "ACTIVE" });
    const refund = makeFundPaymentGroup({ status: "BANK_PAID", is_locked: true, origin: "REFUND" });

    expect(FundPaymentPresenter.toRow(received, []).receipt).toBe("received");
    expect(FundPaymentPresenter.toRow(pending, []).receipt).toBe("pending");
    expect(FundPaymentPresenter.toRow(refund, []).receipt).toBe("refund");
  });

  it("builds fundName from fund_identifier and name when fund is found", () => {
    const fund = makeFund({ id: "fund-1", fund_identifier: "440", name: "CPAM Loire" });
    const group = makeFundPaymentGroup({ fund_id: "fund-1", total_amount: 150000, lines: [] });

    const row = FundPaymentPresenter.toRow(group, [fund]);

    expect(row.fundName).toBe("440 - CPAM Loire");
    expect(row.totalAmount).toBe(150000);
    expect(row.procedureCount).toBe(0);
    expect(row.isLocked).toBe(false);
  });

  it("ticket #590: shows no raw identifier when the fund is not loaded", () => {
    const group = makeFundPaymentGroup({ fund_id: "unknown-fund" });

    const row = FundPaymentPresenter.toRow(group, []);

    expect(row.fundName).toBe("");
  });

  it("FPM-360: shows the care period the backend gives, and none while unknown", () => {
    const group = makeFundPaymentGroup({ id: "g-1" });
    const period = { group_id: "g-1", start: "2026-01-15", end: "2026-02-28" };

    expect(FundPaymentPresenter.toRow(group, [], period)).toMatchObject({
      procedureStartDate: "2026-01-15",
      procedureEndDate: "2026-02-28",
    });
    expect(FundPaymentPresenter.toRow(group, []).procedureStartDate).toBeUndefined();
  });
});

describe("FundPaymentPresenter.toDisplayData", () => {
  it("returns null when fund is undefined", () => {
    expect(FundPaymentPresenter.toDisplayData(undefined)).toBeNull();
  });

  it("extracts fundIdentifier and fundName from fund", () => {
    const fund = makeFund({ fund_identifier: "440", name: "CPAM Loire" });

    const data = FundPaymentPresenter.toDisplayData(fund);

    expect(data).toEqual({ fundIdentifier: "440", fundName: "CPAM Loire" });
  });
});

describe("FundPaymentPresenter.toSelectorOptions", () => {
  it("prepends placeholder and sorts remaining options by fund_identifier", () => {
    // "B" < "a" by codepoint (66 < 97), but "A" < "B" < "a" under locale collation.
    // Using "a" / "B" / "Z" forces a sort that would differ from codepoint order.
    const funds = [
      makeFund({ id: "c", fund_identifier: "a", name: "Alpha lower" }),
      makeFund({ id: "a", fund_identifier: "Z", name: "Zulu" }),
      makeFund({ id: "b", fund_identifier: "B", name: "Bravo" }),
    ];

    const options = FundPaymentPresenter.toSelectorOptions(funds, "-- Sélectionner --");

    expect(options).toHaveLength(4);
    expect(options[0]).toEqual({ label: "-- Sélectionner --", value: "" });
    // localeCompare order: "a" < "B" < "Z" (case-folded); codepoint order would be "B" < "Z" < "a"
    expect(options[1]).toEqual({ label: "a (Alpha lower)", value: "c" });
    expect(options[2]).toMatchObject({ value: "b" }); // "B"
    expect(options[3]).toMatchObject({ value: "a" }); // "Z"
  });
});
