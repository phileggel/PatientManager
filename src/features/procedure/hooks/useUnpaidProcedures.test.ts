import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { makeProcedure } from "@/tests/procedure.factory";
import { useUnpaidProcedures } from "./useUnpaidProcedures";

const getUnpaidProcedures = vi.fn();
vi.mock("../api/gateway", () => ({
  getUnpaidProcedures: (from: string, to: string) => getUnpaidProcedures(from, to),
}));

describe("useUnpaidProcedures (#494)", () => {
  beforeEach(() => {
    getUnpaidProcedures.mockReset();
  });

  it("reads the unpaid procedures of the period, its months as YYYY-MM", async () => {
    const unpaid = {
      procedure: makeProcedure({ id: "p1" }),
      awaited_amount: 20000,
      awaited_from: { kind: "Patient" },
    };
    getUnpaidProcedures.mockResolvedValue({ success: true, data: [unpaid] });
    const period = { from: { month: 8, year: 2026 }, to: { month: 11, year: 2026 } };

    const { result } = renderHook(() => useUnpaidProcedures(true, period, 0));

    await waitFor(() => expect(result.current.unpaid).toEqual([unpaid]));
    expect(getUnpaidProcedures).toHaveBeenCalledWith("2026-08", "2026-11");
  });

  it("reads nothing while the switch is off", () => {
    const period = { from: { month: 8, year: 2026 }, to: { month: 11, year: 2026 } };

    const { result } = renderHook(() => useUnpaidProcedures(false, period, 0));

    expect(getUnpaidProcedures).not.toHaveBeenCalled();
    expect(result.current.unpaid).toEqual([]);
  });
});
