import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { OverpaymentError } from "@/bindings";
import { toastService } from "@/ui/components/snackbar";
import { useCancelRefundDialog } from "./useCancelRefundDialog";

vi.mock("../gateway", () => ({
  cancelOverpayment: vi.fn(),
  createOverpayment: vi.fn(),
  getProcedureRefundByRefundProcedure: vi.fn(),
}));

import * as gateway from "../gateway";

const mockCancel = vi.mocked(gateway.cancelOverpayment);
const mockToast = vi.mocked(toastService.show);

describe("useCancelRefundDialog", () => {
  const onSuccess = vi.fn();
  const onClose = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it.each([
    [false, "Refund cancelled successfully."],
    [true, "Link cancelled."],
  ])("REF-210, REF-256: a cancelled refund (link: %s) says so and closes", async (isLink, said) => {
    mockCancel.mockResolvedValue({ success: true, data: null });

    const { result } = renderHook(() =>
      useCancelRefundDialog({ sourceProcedureId: "proc-1", isLink, onSuccess, onClose }),
    );

    await act(async () => {
      await result.current.handleConfirm();
    });

    expect(mockCancel).toHaveBeenCalledWith({ source_procedure_id: "proc-1" });
    expect(mockToast).toHaveBeenCalledWith("success", said);
    expect(onSuccess).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
    expect(result.current.loading).toBe(false);
  });

  it("REF-210: a failed cancel shows an error and keeps the dialog open", async () => {
    mockCancel.mockResolvedValue({
      success: false,
      error: { code: "RefundRecordNotFound" } as OverpaymentError,
    });

    const { result } = renderHook(() =>
      useCancelRefundDialog({ sourceProcedureId: "proc-1", isLink: false, onSuccess, onClose }),
    );

    await act(async () => {
      await result.current.handleConfirm();
    });

    expect(onSuccess).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    expect(mockToast).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.loading).toBe(false);
  });

  it("shows error toast when gateway throws an exception", async () => {
    mockCancel.mockRejectedValue(new Error("network error"));

    const { result } = renderHook(() =>
      useCancelRefundDialog({ sourceProcedureId: "proc-1", isLink: false, onSuccess, onClose }),
    );

    await act(async () => {
      await result.current.handleConfirm();
    });

    expect(onSuccess).not.toHaveBeenCalled();
    expect(mockToast).toHaveBeenCalledWith("error", "An unexpected error occurred.");
    expect(result.current.loading).toBe(false);
  });

  it("shows unknown error toast when a non-Error exception is thrown", async () => {
    mockCancel.mockRejectedValue("plain string rejection");

    const { result } = renderHook(() =>
      useCancelRefundDialog({ sourceProcedureId: "proc-1", isLink: false, onSuccess, onClose }),
    );

    await act(async () => {
      await result.current.handleConfirm();
    });

    expect(onSuccess).not.toHaveBeenCalled();
    expect(mockToast).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.loading).toBe(false);
  });
});
