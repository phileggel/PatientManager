import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BankEntry } from "@/bindings";
import { makeBankEntry, makeDirectPaymentCandidate } from "@/tests/bank.factory";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";

vi.mock("../gateway", () => ({
  getTransferFundGroupIds: vi.fn(),
  getFundGroupsByIds: vi.fn(),
  updateFundTransfer: vi.fn(),
  // BSM-072 — the backend's total: 10 000 per id, so a test reads which were sent.
  getFundGroupsTotal: vi.fn(async (ids: string[]) => ({ success: true, data: ids.length * 10000 })),
}));
vi.mock("../direct_payment/gateway", () => ({
  getTransferProcedureIds: vi.fn(),
  getProceduresByIds: vi.fn(),
  updateDirectTransfer: vi.fn(),
  getProceduresTotal: vi.fn(async (ids: string[]) => ({ success: true, data: ids.length * 10000 })),
}));

import * as directGateway from "../direct_payment/gateway";
import * as gateway from "../gateway";
import { useEditBankTransferModal } from "./useEditBankTransferModal";

const onCloseNoop = () => {};

const makeFundTransfer = (overrides?: Partial<BankEntry>) =>
  makeBankEntry({
    id: "transfer-fund-1",
    transfer_date: "2026-03-10",
    amount: 150000,
    transfer_type: "FUND_WIRE",
    ...overrides,
  });

const makeDirectTransfer = (overrides?: Partial<BankEntry>) =>
  makeBankEntry({
    id: "transfer-check-1",
    transfer_date: "2026-03-12",
    amount: 120000,
    transfer_type: "PATIENT_CHECK",
    ...overrides,
  });

const mockGroup = {
  group_id: "group-1",
  fund_id: "fund-1",
  payment_date: "2026-03-08",
  total_amount: 150000,
};

const mockProcedure = makeDirectPaymentCandidate({ billed_amount: 120000 });

describe("useEditBankTransferModal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({ success: true, data: [] });
    vi.mocked(directGateway.getTransferProcedureIds).mockResolvedValue({ success: true, data: [] });
    vi.mocked(gateway.getFundGroupsByIds).mockResolvedValue({ success: true, data: [] });
    vi.mocked(directGateway.getProceduresByIds).mockResolvedValue({ success: true, data: [] });
  });

  // ===== A late answer (#742) =====

  it("test_742_a_late_answer_for_the_entry_left_does_not_replace_the_selection", async () => {
    let answerFirst: (value: Awaited<ReturnType<typeof gateway.getTransferFundGroupIds>>) => void =
      () => {};
    vi.mocked(gateway.getTransferFundGroupIds)
      .mockReturnValueOnce(
        new Promise((resolve) => {
          answerFirst = resolve;
        }),
      )
      .mockResolvedValueOnce({ success: true, data: ["group-second"] });
    const first = makeFundTransfer({ id: "transfer-first" });
    const second = makeFundTransfer({ id: "transfer-second" });

    const { result, rerender } = renderHook(
      ({ transfer }) => useEditBankTransferModal(transfer, onCloseNoop),
      { initialProps: { transfer: first } },
    );
    rerender({ transfer: second });
    await waitFor(() => expect(result.current.selectedGroupIds).toEqual(["group-second"]));

    await act(async () => {
      answerFirst({ success: true, data: ["group-first"] });
    });

    expect(result.current.selectedGroupIds).toEqual(["group-second"]);
  });

  // ===== Initialization =====

  it("R21 — initializes transferDate from FUND transfer", async () => {
    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() => expect(gateway.getTransferFundGroupIds).toHaveBeenCalled());

    expect(result.current.transferDate).toBe("2026-03-10");
  });

  it("R21 — initializes transferDate from direct transfer", async () => {
    const transfer = makeDirectTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() => expect(directGateway.getTransferProcedureIds).toHaveBeenCalled());

    expect(result.current.transferDate).toBe("2026-03-12");
  });

  it("does not load anything when transfer is null", () => {
    const { result } = renderHook(() => useEditBankTransferModal(null, vi.fn()));

    expect(result.current.transferDate).toBe("");
    expect(result.current.selectedGroupIds).toEqual([]);
    expect(gateway.getTransferFundGroupIds).not.toHaveBeenCalled();
  });

  it("R21 — loads selectedGroupIds and currentGroups for FUND transfer", async () => {
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({
      success: true,
      data: ["group-1"],
    });
    vi.mocked(gateway.getFundGroupsByIds).mockResolvedValue({ success: true, data: [mockGroup] });

    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() => expect(result.current.currentGroups).toHaveLength(1));

    expect(result.current.selectedGroupIds).toEqual(["group-1"]);
    expect(result.current.currentGroups[0]?.group_id).toBe("group-1");
    expect(gateway.getFundGroupsByIds).toHaveBeenCalledWith(["group-1"]);
  });

  it("BSM-072: the loaded groups' total is the backend's", async () => {
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({
      success: true,
      data: ["group-1", "group-2"],
    });
    vi.mocked(gateway.getFundGroupsByIds).mockResolvedValue({ success: true, data: [mockGroup] });

    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() => expect(result.current.totalAmountMillis).toBe(20000));
    expect(gateway.getFundGroupsTotal).toHaveBeenLastCalledWith(["group-1", "group-2"]);
    expect(directGateway.getProceduresTotal).not.toHaveBeenCalled();
  });

  it("does not call getFundGroupsByIds when FUND transfer has no linked groups", async () => {
    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() => expect(gateway.getTransferFundGroupIds).toHaveBeenCalled());

    expect(gateway.getFundGroupsByIds).not.toHaveBeenCalled();
    expect(result.current.currentGroups).toEqual([]);
  });

  // ===== Direct type loading =====

  it("R21 — loads selectedProcedureIds and currentProcedures for direct transfer", async () => {
    vi.mocked(directGateway.getTransferProcedureIds).mockResolvedValue({
      success: true,
      data: ["proc-1"],
    });
    vi.mocked(directGateway.getProceduresByIds).mockResolvedValue({
      success: true,
      data: [mockProcedure],
    });

    const transfer = makeDirectTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() => expect(result.current.currentProcedures).toHaveLength(1));

    expect(result.current.selectedProcedureIds).toEqual(["proc-1"]);
    expect(result.current.currentProcedures[0]?.procedure_id).toBe("proc-1");
    expect(directGateway.getProceduresByIds).toHaveBeenCalledWith(["proc-1"]);
  });

  // ===== handleSubmit — FUND =====

  it("calls updateFundTransfer with correct args on FUND submit", async () => {
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({
      success: true,
      data: ["group-1"],
    });
    vi.mocked(gateway.getFundGroupsByIds).mockResolvedValue({ success: true, data: [mockGroup] });
    vi.mocked(gateway.updateFundTransfer).mockResolvedValue({
      success: true,
      data: { outcome: "Updated", result: { transfer_id: "transfer-fund-1", linked_count: 1 } },
    });

    const onClose = vi.fn();
    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, onClose));

    await waitFor(() => expect(result.current.selectedGroupIds).toEqual(["group-1"]));

    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });

    expect(gateway.updateFundTransfer).toHaveBeenCalledWith("transfer-fund-1", "2026-03-10", [
      "group-1",
    ]);
    expect(directGateway.updateDirectTransfer).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it("calls updateDirectTransfer with correct args on direct submit", async () => {
    vi.mocked(directGateway.getTransferProcedureIds).mockResolvedValue({
      success: true,
      data: ["proc-1"],
    });
    vi.mocked(directGateway.getProceduresByIds).mockResolvedValue({
      success: true,
      data: [mockProcedure],
    });
    vi.mocked(directGateway.updateDirectTransfer).mockResolvedValue({
      success: true,
      data: { outcome: "Updated", result: { transfer_id: "transfer-check-1", linked_count: 1 } },
    });

    const onClose = vi.fn();
    const transfer = makeDirectTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, onClose));

    await waitFor(() => expect(result.current.selectedProcedureIds).toEqual(["proc-1"]));

    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });

    expect(directGateway.updateDirectTransfer).toHaveBeenCalledWith(
      "transfer-check-1",
      "2026-03-12",
      ["proc-1"],
    );
    expect(gateway.updateFundTransfer).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it("shows error snackbar and does not close when updateFundTransfer fails", async () => {
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({
      success: true,
      data: ["group-1"],
    });
    vi.mocked(gateway.getFundGroupsByIds).mockResolvedValue({ success: true, data: [mockGroup] });
    vi.mocked(gateway.updateFundTransfer).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });

    const onClose = vi.fn();
    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, onClose));

    await waitFor(() => expect(result.current.selectedGroupIds).toEqual(["group-1"]));

    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });

    expect(onClose).not.toHaveBeenCalled();
    expect(vi.mocked(toastService.show)).toHaveBeenCalledWith("error", expect.any(String));
  });

  it("keeps selectedGroupIds empty when getTransferFundGroupIds returns failure", async () => {
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });

    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() => expect(gateway.getTransferFundGroupIds).toHaveBeenCalled());

    expect(result.current.selectedGroupIds).toEqual([]);
    expect(gateway.getFundGroupsByIds).not.toHaveBeenCalled();
  });

  it("keeps currentProcedures empty when getProceduresByIds returns failure", async () => {
    vi.mocked(directGateway.getTransferProcedureIds).mockResolvedValue({
      success: true,
      data: ["proc-1"],
    });
    vi.mocked(directGateway.getProceduresByIds).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });

    const transfer = makeDirectTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() => expect(directGateway.getProceduresByIds).toHaveBeenCalled());

    expect(result.current.currentProcedures).toEqual([]);
  });

  it("shows error toast when handleSubmit throws an exception", async () => {
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({
      success: true,
      data: ["group-1"],
    });
    vi.mocked(gateway.getFundGroupsByIds).mockResolvedValue({ success: true, data: [mockGroup] });
    vi.mocked(gateway.updateFundTransfer).mockRejectedValue(new Error("network error"));

    const onClose = vi.fn();
    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, onClose));

    await waitFor(() => expect(result.current.selectedGroupIds).toEqual(["group-1"]));

    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });

    expect(onClose).not.toHaveBeenCalled();
    expect(vi.mocked(toastService.show)).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.submitting).toBe(false);
  });
});

// BSM-032 (#351): an edit the backend answers unchanged closes with no snackbar.
describe("useEditBankTransferModal — unchanged edit (BSM-032)", () => {
  it("closes the dialog without a success snackbar", async () => {
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({
      success: true,
      data: ["group-1"],
    });
    vi.mocked(gateway.getFundGroupsByIds).mockResolvedValue({ success: true, data: [mockGroup] });
    vi.mocked(gateway.updateFundTransfer).mockResolvedValue({
      success: true,
      data: { outcome: "Unchanged" },
    });
    const onClose = vi.fn();
    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, onClose));
    await waitFor(() => expect(result.current.selectedGroupIds).toEqual(["group-1"]));

    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });

    expect(onClose).toHaveBeenCalled();
    expect(vi.mocked(toastService.show)).not.toHaveBeenCalledWith("success", expect.anything());
  });
});

// #351 — the backend judges the edit (BSM-023 to BSM-025, BSM-030).
describe("useEditBankTransferModal — refusals at the field (BSM-023 to BSM-025)", () => {
  it("sends the edit as it is and shows each reason at its field", async () => {
    vi.mocked(gateway.getTransferFundGroupIds).mockResolvedValue({ success: true, data: [] });
    vi.mocked(gateway.updateFundTransfer).mockResolvedValue({
      success: false,
      error: { code: "BankEntryInvalid", reasons: ["DateMissing", "NothingSelected"] },
    });
    const onClose = vi.fn();
    const transfer = makeFundTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, onClose));
    await waitFor(() => expect(gateway.getTransferFundGroupIds).toHaveBeenCalled());

    act(() => result.current.setTransferDate(""));
    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });

    expect(gateway.updateFundTransfer).toHaveBeenCalledWith("transfer-fund-1", "", []);
    expect(result.current.fieldErrors).toEqual({
      transferDate: "transfer.validate.date_required",
    });
    expect(onClose).not.toHaveBeenCalled();
    expect(toastService.show).not.toHaveBeenCalled();
    expect(soundService.play).toHaveBeenLastCalledWith("refused");

    act(() => result.current.setTransferDate("2026-03-10"));
    expect(result.current.fieldErrors).toEqual({});
    act(() => result.current.handleFundGroupSelectionChange(["group-1"]));
    expect(result.current.fieldErrors).toEqual({});
  });
});

describe("useEditBankTransferModal — a new save and other refusals (BSM-023, BSM-025)", () => {
  it("clears every message on a new save; a refusal not about the fields shows none", async () => {
    vi.mocked(directGateway.getTransferProcedureIds).mockResolvedValue({ success: true, data: [] });
    vi.mocked(directGateway.updateDirectTransfer)
      .mockResolvedValueOnce({
        success: false,
        error: { code: "BankEntryInvalid", reasons: ["NothingSelected"] },
      })
      .mockResolvedValueOnce({
        success: false,
        error: { code: "TransferNotFound", bank_transfer_id: "transfer-check-1" },
      });
    const transfer = makeDirectTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));
    await waitFor(() => expect(directGateway.getTransferProcedureIds).toHaveBeenCalled());
    const save = () =>
      act(async () => {
        await result.current.handleSubmit({
          preventDefault: vi.fn(),
        } as unknown as React.FormEvent);
      });

    await save();
    expect(result.current.fieldErrors).toEqual({});
    act(() => result.current.handleProcedureSelectionChange(["proc-1"]));
    expect(result.current.fieldErrors).toEqual({});

    await save();
    expect(result.current.fieldErrors).toEqual({});
  });
});

// #642 — closing an edited window asks first; an untouched one closes at once.
describe("useEditBankTransferModal — an edited window (#642)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(directGateway.getTransferProcedureIds).mockResolvedValue({
      success: true,
      data: ["proc-1"],
    });
    vi.mocked(directGateway.getProceduresByIds).mockResolvedValue({ success: true, data: [] });
  });

  it("is untouched as loaded, edited once its date or selection changes", async () => {
    const transfer = makeDirectTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));
    await waitFor(() => expect(result.current.selectedProcedureIds).toEqual(["proc-1"]));
    expect(result.current.isDirty).toBe(false);

    act(() => result.current.handleProcedureSelectionChange(["proc-1", "proc-2"]));
    expect(result.current.isDirty).toBe(true);

    act(() => result.current.handleProcedureSelectionChange(["proc-1"]));
    expect(result.current.isDirty).toBe(false);

    act(() => result.current.setTransferDate("2026-03-13"));
    expect(result.current.isDirty).toBe(true);
  });

  it("says a direct payment was updated in the payment's words", async () => {
    vi.mocked(directGateway.updateDirectTransfer).mockResolvedValue({
      success: true,
      data: { outcome: "Updated", result: { transfer_id: "transfer-check-1", linked_count: 1 } },
    });
    const transfer = makeDirectTransfer();
    const { result } = renderHook(() => useEditBankTransferModal(transfer, vi.fn()));
    await waitFor(() => expect(result.current.selectedProcedureIds).toEqual(["proc-1"]));

    act(() => result.current.setTransferDate("2026-03-13"));
    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });

    expect(toastService.show).toHaveBeenCalledWith("success", "Payment updated");
  });
});

describe("useEditBankTransferModal — links that do not load (#642)", () => {
  it("says so instead of opening an empty window", async () => {
    vi.clearAllMocks();
    vi.mocked(directGateway.getTransferProcedureIds).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });
    const transfer = makeDirectTransfer();
    renderHook(() => useEditBankTransferModal(transfer, vi.fn()));

    await waitFor(() =>
      expect(toastService.showSilently).toHaveBeenCalledWith(
        "error",
        "An unexpected error occurred",
      ),
    );
  });
});
