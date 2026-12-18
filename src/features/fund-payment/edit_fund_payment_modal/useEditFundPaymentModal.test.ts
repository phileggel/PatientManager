import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FundPaymentGroup, Patient, Procedure } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import * as gateway from "../gateway";

vi.mock("../gateway");

import { useEditFundPaymentModal } from "./useEditFundPaymentModal";

const makePayment = (overrides?: Partial<FundPaymentGroup>): FundPaymentGroup => ({
  id: "group-1",
  fund_id: "fund-1",
  payment_date: "2025-03-01",
  total_amount: 150000,
  lines: [{ id: "line-1", fund_payment_group_id: "group-1", procedure_id: "proc-1" }],
  status: "ACTIVE",
  is_locked: false,
  origin: "PAYMENT",
  ...overrides,
});

const mockPatients: Patient[] = [
  {
    id: "pat-1",
    name: "Marie Dupont",
    ssn: null,
    is_anonymous: false,
    temp_id: null,
    latest_procedure_type: null,
    latest_fund: null,
    latest_date: "",
    latest_procedure_amount: null,
  },
];

const mockCurrentProcedure: Procedure = {
  id: "proc-1",
  patient_id: "pat-1",
  fund_id: "fund-1",
  procedure_type_id: "pt-1",
  procedure_date: "2025-02-01",
  billed_amount: 75000,
  payment_method: "NONE" as const,
  fund_reconciliation_date: "",

  confirmed_payment_date: "",
  paid_amount: null,
  payment_status: "RECONCILED" as const,
  written_off_on: null,
};

const mockAvailableProcedure: Procedure = {
  id: "proc-2",
  patient_id: "pat-1",
  fund_id: "fund-1",
  procedure_type_id: "pt-1",
  procedure_date: "2025-02-10",
  billed_amount: 50000,
  payment_method: "NONE" as const,
  fund_reconciliation_date: "",

  confirmed_payment_date: "",
  paid_amount: null,
  payment_status: "CREATED" as const,
  written_off_on: null,
};

describe("useEditFundPaymentModal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({ patients: mockPatients, funds: [] });
  });

  it("loads nothing without a payment", () => {
    renderHook(() => useEditFundPaymentModal(null, vi.fn()));

    expect(gateway.getFundPaymentGroupEditData).not.toHaveBeenCalled();
  });

  it("initializes with payment date from group", () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: { current_procedures: [], available_procedures: [] },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    expect(result.current.paymentDate).toBe("2025-03-01");
    expect(result.current.loading).toBe(true);
  });

  it("loads current and available procedures on mount", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [mockCurrentProcedure],
        available_procedures: [mockAvailableProcedure],
      },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));

    expect(result.current.listedProcedures).toHaveLength(1);
    expect(result.current.proceduresForModal).toHaveLength(1);
    expect(gateway.getFundPaymentGroupEditData).toHaveBeenCalledWith("group-1");
  });

  it("pre-selects all current procedures on load", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [mockCurrentProcedure],
        available_procedures: [mockAvailableProcedure],
      },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));

    expect(result.current.selectedIds.has("proc-1")).toBe(true);
    expect(result.current.selectedIds.has("proc-2")).toBe(false);
  });

  it("toggleId removes a selected current procedure", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [mockCurrentProcedure],
        available_procedures: [],
      },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.selectedIds.has("proc-1")).toBe(true);

    act(() => result.current.toggleId("proc-1"));

    expect(result.current.selectedIds.has("proc-1")).toBe(false);
  });

  it("handleProceduresAdded adds procedures to selectedIds", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [mockCurrentProcedure],
        available_procedures: [mockAvailableProcedure],
      },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));

    expect(result.current.selectedIds.has("proc-2")).toBe(false);

    act(() => result.current.handleProceduresAdded([mockAvailableProcedure]));

    expect(result.current.selectedIds.has("proc-2")).toBe(true);
  });

  it("test_622_fpm_510_an_added_procedure_is_listed_with_the_current_ones", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [mockCurrentProcedure],
        available_procedures: [mockAvailableProcedure],
      },
    });
    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));
    await waitFor(() => expect(result.current.loading).toBe(false));

    act(() => result.current.handleProceduresAdded([mockAvailableProcedure]));

    expect(result.current.listedProcedures.map((p) => p.id)).toEqual(["proc-1", "proc-2"]);
  });

  it("handleProceduresAdded closes the select modal", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: { current_procedures: [], available_procedures: [] },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));

    act(() => result.current.openSelectModal());
    expect(result.current.isSelectModalOpen).toBe(true);

    act(() => result.current.handleProceduresAdded([]));
    expect(result.current.isSelectModalOpen).toBe(false);
  });

  it("totalAmount reflects selected procedures", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [mockCurrentProcedure],
        available_procedures: [mockAvailableProcedure],
      },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));

    // Only proc-1 (75000) is selected
    expect(result.current.totalAmount).toBe(75000);

    // Add proc-2 (50000)
    act(() => result.current.handleProceduresAdded([mockAvailableProcedure]));
    expect(result.current.totalAmount).toBe(125000);
  });

  it("getPatientName resolves patient name from store", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: { current_procedures: [], available_procedures: [] },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));

    expect(result.current.getPatientName("pat-1")).toBe("Marie Dupont");
    expect(result.current.getPatientName("unknown")).toBe("unknown");
  });

  it("handleSubmit calls updatePaymentGroupWithProcedures with selected procedures", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [mockCurrentProcedure],
        available_procedures: [],
      },
    });
    vi.mocked(gateway.updatePaymentGroupWithProcedures).mockResolvedValue({
      success: true,
      data: { outcome: "Updated", group: makePayment() },
    });

    const onClose = vi.fn();
    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), onClose));

    await waitFor(() => expect(result.current.loading).toBe(false));

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(gateway.updatePaymentGroupWithProcedures).toHaveBeenCalledWith("group-1", "2025-03-01", [
      mockCurrentProcedure,
    ]);
    expect(onClose).toHaveBeenCalled();
  });

  it("handleSubmit includes added procedures on submit", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [mockCurrentProcedure],
        available_procedures: [mockAvailableProcedure],
      },
    });
    vi.mocked(gateway.updatePaymentGroupWithProcedures).mockResolvedValue({
      success: true,
      data: { outcome: "Updated", group: makePayment() },
    });

    const onClose = vi.fn();
    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), onClose));

    await waitFor(() => expect(result.current.loading).toBe(false));

    act(() => result.current.handleProceduresAdded([mockAvailableProcedure]));

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(gateway.updatePaymentGroupWithProcedures).toHaveBeenCalledWith(
      "group-1",
      "2025-03-01",
      expect.arrayContaining([mockCurrentProcedure, mockAvailableProcedure]),
    );
  });

  it("handleSubmit shows error toast and does not call onClose on API failure", async () => {
    const { toastService } = await import("@/ui/components/snackbar");

    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: { current_procedures: [mockCurrentProcedure], available_procedures: [] },
    });
    vi.mocked(gateway.updatePaymentGroupWithProcedures).mockResolvedValue({
      success: false,
      error: { code: "GroupLocked" },
    });

    const onClose = vi.fn();
    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), onClose));

    await waitFor(() => expect(result.current.loading).toBe(false));

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(onClose).not.toHaveBeenCalled();
    expect(toastService.show).toHaveBeenCalledWith(
      "error",
      expect.stringContaining("bank-reconciled"),
    );
  });

  async function submitted(
    update: Awaited<ReturnType<typeof gateway.updatePaymentGroupWithProcedures>>,
  ) {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: { current_procedures: [mockCurrentProcedure], available_procedures: [] },
    });
    vi.mocked(gateway.updatePaymentGroupWithProcedures).mockResolvedValue(update);
    const onClose = vi.fn();
    const hook = renderHook(() => useEditFundPaymentModal(makePayment(), onClose));
    await waitFor(() => expect(hook.result.current.loading).toBe(false));
    return { ...hook, onClose };
  }

  async function submit(result: { current: ReturnType<typeof useEditFundPaymentModal> }) {
    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });
  }

  it("FPM-300Ab: an edit with nothing ticked is sent, and its refusal shows under the list", async () => {
    const { toastService } = await import("@/ui/components/snackbar");
    const { result, onClose } = await submitted({
      success: false,
      error: { code: "FundPaymentGroupInvalid", reasons: ["NothingSelected"] },
    });

    act(() => result.current.toggleId("proc-1"));
    await submit(result);

    expect(gateway.updatePaymentGroupWithProcedures).toHaveBeenCalledWith(
      "group-1",
      "2025-03-01",
      [],
    );
    expect(result.current.errors).toEqual({ procedures: "Please select at least one procedure" });
    expect(onClose).not.toHaveBeenCalled();
    expect(toastService.show).not.toHaveBeenCalled();
  });

  it("FPM-300Aa: a cleared date is sent, its refusal shows under the date and goes once it is edited", async () => {
    const { result } = await submitted({
      success: false,
      error: { code: "FundPaymentGroupInvalid", reasons: ["DateMissing"] },
    });

    act(() => result.current.setPaymentDate(""));
    await submit(result);
    expect(result.current.errors).toEqual({ paymentDate: "Payment date is required" });

    act(() => result.current.setPaymentDate("2025-03-02"));
    expect(result.current.errors).toEqual({});
  });

  it("a refusal shown under a field goes when the next save is answered otherwise", async () => {
    const { result } = await submitted({
      success: false,
      error: { code: "FundPaymentGroupInvalid", reasons: ["NothingSelected"] },
    });
    await submit(result);
    expect(result.current.errors).toEqual({ procedures: "Please select at least one procedure" });

    vi.mocked(gateway.updatePaymentGroupWithProcedures).mockResolvedValue({
      success: false,
      error: { code: "GroupLocked" },
    });
    await submit(result);

    expect(result.current.errors).toEqual({});
  });

  it("a refusal shown under a field goes when another payment is opened", async () => {
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: { current_procedures: [mockCurrentProcedure], available_procedures: [] },
    });
    vi.mocked(gateway.updatePaymentGroupWithProcedures).mockResolvedValue({
      success: false,
      error: { code: "FundPaymentGroupInvalid", reasons: ["NothingSelected"] },
    });
    const first = makePayment();
    const second = makePayment({ id: "group-2" });
    const onClose = vi.fn();
    const { result, rerender } = renderHook(
      ({ payment }) => useEditFundPaymentModal(payment, onClose),
      { initialProps: { payment: first } },
    );
    await waitFor(() => expect(result.current.loading).toBe(false));
    await submit(result);
    expect(result.current.errors).not.toEqual({});

    rerender({ payment: second });

    await waitFor(() => expect(result.current.errors).toEqual({}));
  });

  it("FPM-300Bb: a procedure unticked then ticked again is sent as it was", async () => {
    const { toastService } = await import("@/ui/components/snackbar");
    const { result, onClose } = await submitted({ success: true, data: { outcome: "Unchanged" } });

    act(() => result.current.toggleId("proc-1"));
    act(() => result.current.toggleId("proc-1"));
    await submit(result);

    expect(gateway.updatePaymentGroupWithProcedures).toHaveBeenCalledWith("group-1", "2025-03-01", [
      mockCurrentProcedure,
    ]);
    expect(onClose).toHaveBeenCalled();
    expect(toastService.show).not.toHaveBeenCalled();
  });

  it("FPM-300Ba: an edit answered unchanged closes the window with no message", async () => {
    const { toastService } = await import("@/ui/components/snackbar");
    const { result, onClose } = await submitted({ success: true, data: { outcome: "Unchanged" } });

    await submit(result);

    expect(onClose).toHaveBeenCalled();
    expect(toastService.show).not.toHaveBeenCalled();
  });

  it("shows error toast on load failure", async () => {
    const { toastService } = await import("@/ui/components/snackbar");

    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });

    const { result } = renderHook(() => useEditFundPaymentModal(makePayment(), vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));

    expect(toastService.show).toHaveBeenCalledWith("error", expect.stringMatching(/database/i));
  });
});
