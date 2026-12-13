/// <reference types="vitest/globals" />

import { describe, expect, it } from "vitest";
import type { ProcedureStatus } from "@/bindings";
import { makeProcedure, makeProcedureRow } from "@/tests/procedure.factory";
import {
  canWriteOff,
  isBlockingStatus,
  isLinkOffered,
  isRefundOffered,
} from "./procedure-row.types";

describe("isRefundOffered (REF-010)", () => {
  it.each<[ProcedureStatus, boolean]>([
    ["FUND_PAID", true],
    ["PARTIALLY_FUND_PAID", true],
    ["IMPORT_FUND_PAID", true],
    ["RECONCILED", false],
    ["IMPORT_DIRECTLY_PAID", false],
    ["OVERPAID", false],
  ])("%s: %s", (status, expected) => {
    expect(isRefundOffered(makeProcedure({ payment_status: status }))).toBe(expected);
  });

  it("is not offered on an amount the fund took back", () => {
    const line = makeProcedure({ payment_status: "FUND_PAID", billed_amount: -76800 });
    expect(isRefundOffered(line)).toBe(false);
  });
});

describe("isLinkOffered (REF-250)", () => {
  it.each<[ProcedureStatus, number, boolean]>([
    ["RECONCILED", -76800, true],
    ["FUND_PAID", -76800, true],
    ["FUND_PAID", 76800, false],
    ["CREATED", -76800, false],
    ["DIRECTLY_PAID", -76800, false],
    ["OVERPAYMENT_REFUND", -76800, false],
  ])("%s, %i: %s", (status, amount, expected) => {
    const line = makeProcedure({ payment_status: status, billed_amount: amount });
    expect(isLinkOffered(line)).toBe(expected);
  });
});

describe("isBlockingStatus", () => {
  it.each([
    "RECONCILED",
    "PARTIALLY_RECONCILED",
    "FUND_PAID",
    "PARTIALLY_FUND_PAID",
    "DIRECTLY_PAID",
  ])("returns true for blocking status %s", (status) => {
    expect(isBlockingStatus(status)).toBe(true);
  });

  it.each(["CREATED", "NONE", "IMPORT_DIRECTLY_PAID", "IMPORT_FUND_PAID"])(
    "returns false for non-blocking status %s",
    (status) => {
      expect(isBlockingStatus(status)).toBe(false);
    },
  );

  it("returns false for null", () => {
    expect(isBlockingStatus(null)).toBe(false);
  });
});

// PRO-340 — the statuses PRO-330 counts as unpaid, as `ProcedureStatus::is_unpaid` lists them.
describe("canWriteOff", () => {
  it.each([
    ["NONE", true],
    ["CREATED", true],
    ["PARTIALLY_RECONCILED", true],
    ["PARTIALLY_FUND_PAID", true],
    ["RECONCILED", false],
    ["FUND_PAID", false],
    ["DIRECTLY_PAID", false],
    ["IMPORT_DIRECTLY_PAID", true],
    ["IMPORT_FUND_PAID", true],
    ["OVERPAID", false],
    ["OVERPAYMENT_REFUND", false],
  ])("%s awaiting 25,00 € → %s", (status, expected) => {
    expect(canWriteOff(makeProcedureRow({ status, billedAmount: 45, paidAmount: 20 }))).toBe(
      expected,
    );
  });

  it.each(["IMPORT_FUND_PAID", "IMPORT_DIRECTLY_PAID"])(
    "pro-s1 refuses %s paid in full",
    (status) => {
      expect(canWriteOff(makeProcedureRow({ status, billedAmount: 50, paidAmount: 50 }))).toBe(
        false,
      );
    },
  );

  it("refuses a row that awaits nothing or is already written off", () => {
    expect(
      canWriteOff(makeProcedureRow({ status: "CREATED", billedAmount: 45, paidAmount: 45 })),
    ).toBe(false);
    expect(
      canWriteOff(
        makeProcedureRow({ status: "CREATED", billedAmount: 45, writtenOffOn: "2026-12-12" }),
      ),
    ).toBe(false);
  });
});
