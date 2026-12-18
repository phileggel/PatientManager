import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/bindings", () => ({
  commands: { getFundPaymentGroupEditData: vi.fn() },
}));

vi.mock("@/infra/logger", () => ({
  logger: { info: vi.fn(), error: vi.fn(), debug: vi.fn(), warn: vi.fn() },
}));

import { commands } from "@/bindings";
import { getFundPaymentGroupEditData } from "./gateway";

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
