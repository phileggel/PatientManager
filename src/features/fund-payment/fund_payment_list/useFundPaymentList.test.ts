import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { makeFund } from "@/tests/fund.factory";
import { makeFundPaymentGroup } from "@/tests/fund-payment.factory";

vi.mock("../gateway", () => ({
  getFundPaymentCarePeriods: vi.fn(),
  deleteFundPaymentGroup: vi.fn(),
}));

vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: vi.fn(), showSilently: vi.fn() },
}));

import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import { useFundPaymentList } from "./useFundPaymentList";

const mockRead = vi.mocked(gateway.getFundPaymentCarePeriods);
const mockDelete = vi.mocked(gateway.deleteFundPaymentGroup);
const mockToast = vi.mocked(toastService.show);

const FUND = makeFund({ id: "fund-1", fund_identifier: "440", name: "CPAM" });

function seedStore(groups = [makeFundPaymentGroup({ id: "g-1", fund_id: "fund-1" })]) {
  useCacheStore.setState({
    funds: [FUND],
    fundPaymentGroups: groups,
    fundPaymentGroupsLoading: false,
  });
}

describe("useFundPaymentList", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({ funds: [], fundPaymentGroups: [], fundPaymentGroupsLoading: false });
  });

  it("FPM-360: gives each payment the care period the backend has for it", async () => {
    seedStore([
      makeFundPaymentGroup({ id: "g-1", fund_id: "fund-1" }),
      makeFundPaymentGroup({ id: "g-2", fund_id: "fund-1" }),
    ]);
    mockRead.mockResolvedValue({
      success: true,
      data: [
        { group_id: "g-2", start: "2026-03-01", end: "2026-03-01" },
        { group_id: "g-1", start: "2026-01-15", end: "2026-02-28" },
      ],
    });

    const { result } = renderHook(() => useFundPaymentList());

    await waitFor(() =>
      expect(result.current.fundPaymentRows).toMatchObject([
        { id: "g-1", procedureStartDate: "2026-01-15", procedureEndDate: "2026-02-28" },
        { id: "g-2", procedureStartDate: "2026-03-01", procedureEndDate: "2026-03-01" },
      ]),
    );
    expect(mockToast).not.toHaveBeenCalled();
  });

  it("shows an error toast and renders rows without range when the gateway fails", async () => {
    seedStore([
      makeFundPaymentGroup({
        id: "g-1",
        fund_id: "fund-1",
        lines: [{ id: "l1", fund_payment_group_id: "g-1", procedure_id: "p1" }],
      }),
    ]);
    mockRead.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });

    const { result } = renderHook(() => useFundPaymentList());

    await waitFor(() =>
      expect(toastService.showSilently).toHaveBeenCalledWith("error", expect.any(String)),
    );
    const row = result.current.fundPaymentRows[0];
    expect(row?.procedureStartDate).toBeUndefined();
    expect(row?.procedureEndDate).toBeUndefined();
  });

  describe("#875: a procedure changes while the list is shown", () => {
    const changed = () => act(async () => window.dispatchEvent(new Event("procedure_updated")));

    async function listed() {
      seedStore([
        makeFundPaymentGroup({
          id: "g-1",
          fund_id: "fund-1",
          lines: [{ id: "l1", fund_payment_group_id: "g-1", procedure_id: "p1" }],
        }),
      ]);
      mockRead.mockResolvedValueOnce({
        success: true,
        data: [{ group_id: "g-1", start: "2026-01-15", end: "2026-01-15" }],
      });
      const { result } = renderHook(() => useFundPaymentList());
      const careStart = () => result.current.fundPaymentRows[0]?.procedureStartDate;
      await waitFor(() => expect(careStart()).toBe("2026-01-15"));
      return careStart;
    }

    it("its new date is in the care period", async () => {
      const careStart = await listed();
      mockRead.mockResolvedValueOnce({
        success: true,
        data: [{ group_id: "g-1", start: "2026-03-02", end: "2026-03-02" }],
      });

      await changed();

      expect(careStart()).toBe("2026-03-02");
    });

    it("a read that fails leaves the care period shown, and says so", async () => {
      const careStart = await listed();
      mockRead.mockResolvedValueOnce({ success: false, error: { code: "DatabaseError" } });

      await changed();

      expect(careStart()).toBe("2026-01-15");
      expect(toastService.showSilently).toHaveBeenCalledWith("error", expect.any(String));
    });
  });

  it("deleteGroup returns true and shows a success toast with the fund name", async () => {
    seedStore();
    mockRead.mockResolvedValue({ success: true, data: [] });
    mockDelete.mockResolvedValue({ success: true, data: undefined });

    const { result } = renderHook(() => useFundPaymentList());

    await expect(result.current.deleteGroup("g-1", "CPAM")).resolves.toBe(true);
    expect(mockDelete).toHaveBeenCalledWith("g-1");
    expect(mockToast).toHaveBeenCalledWith("success", expect.stringContaining("CPAM"));
  });

  it("deleteGroup returns false and toasts the translated error on a typed failure", async () => {
    seedStore();
    mockRead.mockResolvedValue({ success: true, data: [] });
    mockDelete.mockResolvedValue({ success: false, error: { code: "RefundGroupProtected" } });

    const { result } = renderHook(() => useFundPaymentList());

    await expect(result.current.deleteGroup("g-1", "CPAM")).resolves.toBe(false);
    expect(mockToast).toHaveBeenCalledWith("error", expect.stringMatching(/refund/i));
  });
});
