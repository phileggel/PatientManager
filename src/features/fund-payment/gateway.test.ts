import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/bindings", () => ({
  commands: {
    getFundPaymentGroupEditData: vi.fn(),
    getFundPaymentGroupTotalWith: vi.fn(),
    getNewFundPaymentGroupTotal: vi.fn(),
    getFundPaymentCarePeriods: vi.fn(),
  },
}));

vi.mock("@/infra/logger", () => ({
  logger: { info: vi.fn(), error: vi.fn(), debug: vi.fn(), warn: vi.fn() },
}));

import { commands } from "@/bindings";
import {
  getFundPaymentCarePeriods,
  getFundPaymentGroupEditData,
  getFundPaymentGroupTotalWith,
  getNewFundPaymentTotal,
} from "./gateway";

const mockEditData = vi.mocked(commands.getFundPaymentGroupEditData);

describe("getFundPaymentGroupEditData", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("FPM-110: asks for the group alone and returns its procedures", async () => {
    const data = { current_procedures: [], available_procedures: [] };
    mockEditData.mockResolvedValue({ status: "ok", data });

    await expect(getFundPaymentGroupEditData("group-1")).resolves.toEqual({
      success: true,
      data,
    });
    expect(mockEditData).toHaveBeenCalledWith("group-1");
  });

  it("returns the typed error of a refusal", async () => {
    const error = { code: "PaymentGroupNotFound", fund_payment_group_id: "group-1" } as const;
    mockEditData.mockResolvedValue({ status: "error", error });

    await expect(getFundPaymentGroupEditData("group-1")).resolves.toEqual({
      success: false,
      error,
    });
  });
});

describe("getFundPaymentGroupTotalWith", () => {
  it("fpm-560 returns the total, or the refusal", async () => {
    const total = vi.mocked(commands.getFundPaymentGroupTotalWith);
    const error = { code: "DatabaseError" } as const;
    total.mockResolvedValueOnce({ status: "ok", data: 55000 });
    total.mockResolvedValueOnce({ status: "error", error });

    await expect(getFundPaymentGroupTotalWith("group-1", ["proc-1"])).resolves.toEqual({
      success: true,
      data: 55000,
    });
    await expect(getFundPaymentGroupTotalWith("group-1", [])).resolves.toEqual({
      success: false,
      error,
    });
    expect(total).toHaveBeenCalledWith("group-1", ["proc-1"]);
  });
});

describe("getNewFundPaymentTotal", () => {
  it("fpm-520 returns the total of the procedures, or the refusal", async () => {
    const total = vi.mocked(commands.getNewFundPaymentGroupTotal);
    const error = { code: "DatabaseError" } as const;
    total.mockResolvedValueOnce({ status: "ok", data: 55000 });
    total.mockResolvedValueOnce({ status: "error", error });

    await expect(getNewFundPaymentTotal(["proc-1"])).resolves.toEqual({
      success: true,
      data: 55000,
    });
    await expect(getNewFundPaymentTotal(["proc-1"])).resolves.toEqual({ success: false, error });
    expect(total).toHaveBeenCalledWith(["proc-1"]);
  });
});

describe("getFundPaymentCarePeriods", () => {
  it("fpm-361 returns the periods, or the refusal", async () => {
    const read = vi.mocked(commands.getFundPaymentCarePeriods);
    const data = [{ group_id: "group-1", start: "2026-01-03", end: "2026-01-15" }];
    const error = { code: "DatabaseError" } as const;
    read.mockResolvedValueOnce({ status: "ok", data });
    read.mockResolvedValueOnce({ status: "error", error });

    await expect(getFundPaymentCarePeriods()).resolves.toEqual({ success: true, data });
    await expect(getFundPaymentCarePeriods()).resolves.toEqual({ success: false, error });
  });
});
