import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BankAccount, OverpaymentError, OverpaymentInvalidReason } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makeProcedure } from "@/tests/procedure.factory";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import { useRecordOverpaymentModal } from "./useRecordOverpaymentModal";

vi.mock("../gateway", () => ({
  checkOverpayment: vi.fn(),
  createOverpayment: vi.fn(),
  cancelOverpayment: vi.fn(),
  getProcedureRefundByRefundProcedure: vi.fn(),
  getRefundSource: vi.fn(),
}));

import * as gateway from "../gateway";

const mockCheck = vi.mocked(gateway.checkOverpayment);
const mockCreate = vi.mocked(gateway.createOverpayment);

/** The backend's REF-045 refusal. */
const refusal = (...reasons: OverpaymentInvalidReason[]) => ({
  success: false as const,
  error: { code: "OverpaymentInvalid" as const, reasons },
});
const mockSource = vi.mocked(gateway.getRefundSource);
/** The backend's answer on the source: 30,00 € received, and its original account. */
const sourceWith = (bank_account_id: string | null) => ({
  success: true as const,
  data: { refund_amount: 30_000, bank_account_id },
});
const mockToast = vi.mocked(toastService.show);

const SOURCE_PROCEDURE = makeProcedure({
  id: "proc-1",
  fund_reconciliation_date: "",
  confirmed_payment_date: "",
});
const MOCK_ACCOUNT: BankAccount = { id: "ba-1", name: "Main Account", iban: null };

const makeHook = (sourceProcedure = SOURCE_PROCEDURE) => {
  const onSuccess = vi.fn();
  const onClose = vi.fn();
  const { result } = renderHook(() =>
    useRecordOverpaymentModal({ sourceProcedure, onSuccess, onClose }),
  );
  return { result, onSuccess, onClose };
};

describe("useRecordOverpaymentModal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockSource.mockResolvedValue(sourceWith(null));
    useCacheStore.setState({ bankAccounts: [] });
  });

  // REF-070
  it("pre-fills bankAccountId when exactly one bank account exists", () => {
    useCacheStore.setState({ bankAccounts: [MOCK_ACCOUNT] });
    const { result } = makeHook();
    expect(result.current.bankAccountId).toBe("ba-1");
  });

  describe("REF-070 with several accounts", () => {
    const second: BankAccount = { id: "ba-2", name: "Second", iban: null };

    it("pre-fills the account of the source's original transfer", async () => {
      useCacheStore.setState({ bankAccounts: [MOCK_ACCOUNT, second] });
      mockSource.mockResolvedValue(sourceWith("ba-2"));
      const { result } = makeHook();
      await waitFor(() => expect(result.current.bankAccountId).toBe("ba-2"));
      expect(mockSource).toHaveBeenCalledWith("proc-1");
    });

    it.each([
      ["not resolvable", sourceWith(null)],
      ["no longer in the list", sourceWith("ba-gone")],
    ])("stays empty when the account is %s", async (_case, answer) => {
      useCacheStore.setState({ bankAccounts: [MOCK_ACCOUNT, second] });
      mockSource.mockResolvedValue(answer);
      const { result } = makeHook();
      await waitFor(() => expect(mockSource).toHaveBeenCalled());
      await act(async () => {});
      expect(result.current.bankAccountId).toBe("");
    });

    it("REF-071: stays empty when the account cannot be read", async () => {
      useCacheStore.setState({ bankAccounts: [MOCK_ACCOUNT, second] });
      mockSource.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });
      const { result } = makeHook();
      await waitFor(() =>
        expect(toastService.showSilently).toHaveBeenCalledWith("error", expect.any(String)),
      );
      expect(result.current.bankAccountId).toBe("");
    });

    it("REF-071: stays empty when the lookup throws", async () => {
      useCacheStore.setState({ bankAccounts: [MOCK_ACCOUNT, second] });
      mockSource.mockRejectedValue(new Error("ipc down"));
      const { result } = makeHook();
      await waitFor(() =>
        expect(toastService.showSilently).toHaveBeenCalledWith(
          "error",
          "An unexpected error occurred.",
        ),
      );
      expect(result.current.bankAccountId).toBe("");
    });

    it("REF-072: the selector is usable while the pre-fill is pending", async () => {
      useCacheStore.setState({ bankAccounts: [MOCK_ACCOUNT, second] });
      mockSource.mockReturnValue(new Promise(() => {}));
      const { result } = makeHook();
      await waitFor(() => expect(mockSource).toHaveBeenCalled());
      expect(result.current.bankAccountId).toBe("");
      expect(result.current.loading).toBe(false);
    });

    it("REF-073: never overwrites a choice the user already made", async () => {
      useCacheStore.setState({ bankAccounts: [MOCK_ACCOUNT, second] });
      let answer: (value: ReturnType<typeof sourceWith>) => void = () => {};
      mockSource.mockReturnValue(
        new Promise((resolve) => {
          answer = resolve;
        }),
      );
      const { result } = makeHook();
      act(() => result.current.setBankAccountId("ba-1"));
      await act(async () => answer(sourceWith("ba-2")));
      expect(result.current.bankAccountId).toBe("ba-1");
    });
  });

  it("REF-031: proposes the local date, not the UTC one", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 0, 1, 0, 30));
    const utc = vi.spyOn(Date.prototype, "toISOString").mockReturnValue("2025-12-31T23:30:00.000Z");
    try {
      const { result } = makeHook();
      expect(result.current.refundDate).toBe("2026-01-01");
    } finally {
      utc.mockRestore();
      vi.useRealTimers();
    }
  });

  it("REF-045a: an empty form is sent, and each refusal shows under its field", async () => {
    mockCheck.mockResolvedValue(
      refusal("DateMissing", "TransferTypeMissing", "BankAccountMissing"),
    );
    const { result } = makeHook();
    act(() => result.current.setRefundDate(""));

    await act(async () => result.current.handleSubmit());

    expect(mockCheck).toHaveBeenCalledWith({
      source_procedure_id: "proc-1",
      refund_date: "",
      transfer_type: "",
      bank_account_id: "",
      reason: null,
    });
    expect(result.current.fieldErrors).toEqual({
      refundDate: "Repayment date is required.",
      transferType: "Payment method is required.",
      bankAccountId: "Bank account is required.",
    });
    expect(result.current.showConfirmation).toBe(false);
  });

  it("REF-045: a refusal goes from under its field once that field is edited", async () => {
    mockCheck.mockResolvedValue(refusal("DateInFuture", "ReasonTooLong"));
    const { result } = makeHook();
    await act(async () => result.current.handleSubmit());
    expect(result.current.fieldErrors).toEqual({
      refundDate: "The date must not be in the future.",
      reason: "Reason must not exceed 255 characters.",
    });

    act(() => result.current.setRefundDate("2026-01-02"));

    expect(result.current.fieldErrors).toEqual({
      reason: "Reason must not exceed 255 characters.",
    });
  });

  it("REF-046a: an accepted check opens the summary, nothing recorded", async () => {
    mockCheck.mockResolvedValue({ success: true, data: null });
    const { result } = makeHook();
    act(() => {
      result.current.setTransferType("CreditCard");
      result.current.setBankAccountId("ba-1");
    });

    await act(async () => result.current.handleSubmit());

    expect(mockCheck).toHaveBeenCalledWith(
      expect.objectContaining({ transfer_type: "CreditCard" }),
    );
    expect(result.current.showConfirmation).toBe(true);
    expect(result.current.fieldErrors).toEqual({});
    expect(mockCreate).not.toHaveBeenCalled();
  });

  it("ticket #1062: a check that throws shows a translated message", async () => {
    mockCheck.mockRejectedValue(new Error("ipc down"));
    const { result } = makeHook();

    await act(async () => result.current.handleSubmit());

    expect(mockToast).toHaveBeenCalledWith("error", "An unexpected error occurred.");
    expect(result.current.showConfirmation).toBe(false);
  });

  it("REF-046b: a refused check names the account, the summary stays shut", async () => {
    mockCheck.mockResolvedValue(refusal("BankAccountMissing"));
    const { result } = makeHook();

    await act(async () => result.current.handleSubmit());

    expect(result.current.fieldErrors).toEqual({ bankAccountId: "Bank account is required." });
    expect(result.current.showConfirmation).toBe(false);
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("REF-045: a refusal on recording goes back to the details, under the field", async () => {
    mockCheck.mockResolvedValue({ success: true, data: null });
    mockCreate.mockResolvedValue(refusal("DateBeforePayment"));
    const { result, onSuccess } = makeHook();
    await act(async () => result.current.handleSubmit());

    await act(async () => result.current.handleConfirm());

    expect(result.current.showConfirmation).toBe(false);
    expect(result.current.fieldErrors).toEqual({
      refundDate: "The date is before the procedure's payment.",
    });
    expect(onSuccess).not.toHaveBeenCalled();
    expect(mockToast).not.toHaveBeenCalled();
  });

  it("handleConfirm calls onSuccess and onClose when gateway returns success", async () => {
    mockCreate.mockResolvedValue({ success: true, data: null });
    const { result, onSuccess, onClose } = makeHook();
    await act(async () => {
      await result.current.handleConfirm();
    });
    expect(onSuccess).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
    expect(result.current.loading).toBe(false);
  });

  it("handleConfirm shows error toast and does not call onSuccess on gateway failure", async () => {
    mockCreate.mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" } as OverpaymentError,
    });
    const { result, onSuccess } = makeHook();
    await act(async () => {
      await result.current.handleConfirm();
    });
    expect(onSuccess).not.toHaveBeenCalled();
    expect(mockToast).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.loading).toBe(false);
  });

  it("handleConfirm shows error toast and does not call onSuccess on exception", async () => {
    mockCreate.mockRejectedValue(new Error("network error"));
    const { result, onSuccess } = makeHook();
    await act(async () => {
      await result.current.handleConfirm();
    });
    expect(onSuccess).not.toHaveBeenCalled();
    expect(mockToast).toHaveBeenCalledWith("error", "An unexpected error occurred.");
    expect(result.current.loading).toBe(false);
  });

  it("handleConfirm shows unknown error toast when a non-Error exception is thrown", async () => {
    mockCreate.mockRejectedValue("plain string rejection");
    const { result, onSuccess } = makeHook();
    await act(async () => {
      await result.current.handleConfirm();
    });
    expect(onSuccess).not.toHaveBeenCalled();
    expect(mockToast).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.loading).toBe(false);
  });

  it("handleCancelConfirmation resets showConfirmation to false", async () => {
    mockCheck.mockResolvedValue({ success: true, data: null });
    const { result } = makeHook();
    await act(async () => result.current.handleSubmit());
    expect(result.current.showConfirmation).toBe(true);
    act(() => result.current.handleCancelConfirmation());
    expect(result.current.showConfirmation).toBe(false);
  });
});
