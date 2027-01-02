import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { makeBankEntry } from "@/tests/bank.factory";
import { useBankTransferStore } from "./store";
import { useBankTransferOperations } from "./useBankTransferOperations";

vi.mock("./gateway", () => ({ deleteFundTransfer: vi.fn() }));
vi.mock("./direct_payment/gateway", () => ({
  readDirectPayments: vi.fn(),
  deleteDirectTransfer: vi.fn(),
}));

import { deleteDirectTransfer, readDirectPayments } from "./direct_payment/gateway";
import { deleteFundTransfer } from "./gateway";

const mockRead = vi.mocked(readDirectPayments);
const TRANSFER_1 = makeBankEntry({ id: "t1" });
const TRANSFER_2 = makeBankEntry({ id: "t2" });

describe("useBankTransferOperations", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useBankTransferStore.setState({ transfers: [], loading: false, error: null });
  });

  it("calls readDirectPayments on mount and populates transfers", async () => {
    mockRead.mockResolvedValue({ success: true, data: [TRANSFER_1] });
    const { result } = renderHook(() => useBankTransferOperations("direct"));
    await waitFor(() => expect(result.current.transfers).toHaveLength(1));
    expect(result.current.transfers[0]?.id).toBe("t1");
    expect(result.current.isLoading).toBe(false);
  });

  it("sets store error when readDirectPayments returns failure", async () => {
    mockRead.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });
    const { result } = renderHook(() => useBankTransferOperations("direct"));
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.error).toBeTruthy();
    expect(result.current.transfers).toHaveLength(0);
  });

  it("re-fetches when banktransfer_updated event fires", async () => {
    mockRead.mockResolvedValue({ success: true, data: [] });
    const { result } = renderHook(() => useBankTransferOperations("direct"));
    await waitFor(() => expect(mockRead).toHaveBeenCalledTimes(1));

    mockRead.mockResolvedValue({ success: true, data: [TRANSFER_2] });
    act(() => window.dispatchEvent(new Event("banktransfer_updated")));

    await waitFor(() => expect(result.current.transfers).toHaveLength(1));
    expect(result.current.transfers[0]?.id).toBe("t2");
  });

  it("#869: a re-fetch that succeeds clears the error of the first read", async () => {
    mockRead.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });
    const { result } = renderHook(() => useBankTransferOperations("direct"));
    await waitFor(() => expect(result.current.error).toBeTruthy());

    mockRead.mockResolvedValue({ success: true, data: [] });
    act(() => window.dispatchEvent(new Event("banktransfer_updated")));

    await waitFor(() => expect(result.current.error).toBeNull());
  });

  it("leaves existing transfers untouched when a re-fetch from the event fails", async () => {
    mockRead.mockResolvedValue({ success: true, data: [TRANSFER_1] });
    const { result } = renderHook(() => useBankTransferOperations("direct"));
    await waitFor(() => expect(result.current.transfers).toHaveLength(1));

    // The event handler only commits on success; a failed re-fetch is ignored
    // (no error surfaced, the prior list stays) — exercises the guard's false branch.
    mockRead.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });
    act(() => window.dispatchEvent(new Event("banktransfer_updated")));

    await waitFor(() => expect(mockRead).toHaveBeenCalledTimes(2));
    expect(result.current.transfers).toHaveLength(1);
    expect(result.current.transfers[0]?.id).toBe("t1");
  });

  it("R5: each page deletes its own kind of entry", () => {
    mockRead.mockResolvedValue({ success: true, data: [] });
    const direct = renderHook(() => useBankTransferOperations("direct")).result.current;
    const fund = renderHook(() => useBankTransferOperations("fund")).result.current;

    expect(direct.deleteTransfer).toBe(deleteDirectTransfer);
    expect(fund.deleteTransfer).toBe(deleteFundTransfer);
  });
});
