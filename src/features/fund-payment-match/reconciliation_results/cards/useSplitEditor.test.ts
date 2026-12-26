import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { NormalizedPdfLine } from "@/bindings";
import { useSplitEditor } from "./useSplitEditor";

vi.mock("../../gateway", () => ({ checkSplitIntoProcedures: vi.fn() }));
vi.mock("@/ui/components/snackbar", () => ({ toastService: { show: vi.fn() } }));

import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../../gateway";

const LINE: NormalizedPdfLine = {
  line_index: 4,
  payment_date: "2026-10-05",
  invoice_number: "F-1",
  fund_name: "CPAM n° 931",
  patient_name: "Test Patient",
  ssn: "1000000000000",
  nature: "SEANCE",
  procedure_start_date: "2026-09-01",
  procedure_end_date: "2026-09-30",
  is_period: true,
  amount: 135000,
};

const onAccept = vi.fn();

describe("useSplitEditor", () => {
  beforeEach(() => vi.clearAllMocks());

  it("PDM-073: opens with one row at the line's start date and no amount", () => {
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));
    expect(result.current.rows).toEqual([{ date: "2026-09-01", amount: null }]);
  });

  it("PDM-072: an answer that comes once the editor is closed changes nothing", async () => {
    let answer: (result: { success: true; data: null }) => void = () => {};
    vi.mocked(gateway.checkSplitIntoProcedures).mockReturnValue(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    const { result, unmount } = renderHook(() => useSplitEditor(LINE, onAccept));
    let checked: Promise<void> = Promise.resolve();
    act(() => {
      checked = result.current.validate();
    });

    unmount();
    answer({ success: true, data: null });
    await checked;

    expect(onAccept).not.toHaveBeenCalled();
  });

  it("PDM-072: a check that throws once the editor is closed shows no message", async () => {
    let fail: (reason: Error) => void = () => {};
    vi.mocked(gateway.checkSplitIntoProcedures).mockReturnValue(
      new Promise((_, reject) => {
        fail = reject;
      }),
    );
    const { result, unmount } = renderHook(() => useSplitEditor(LINE, onAccept));
    let checked: Promise<void> = Promise.resolve();
    act(() => {
      checked = result.current.validate();
    });

    unmount();
    fail(new Error("the call is lost"));
    await checked;

    expect(toastService.show).not.toHaveBeenCalled();
  });

  it("PDM-076: a check that throws while the editor is open says so", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockRejectedValue(new Error("the call is lost"));
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));

    await act(async () => {
      await result.current.validate();
    });

    expect(toastService.show).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.checking).toBe(false);
  });

  it("PDM-079: the total is the sum of the rows, for display only", () => {
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));
    act(() => {
      result.current.setAmount(0, 45);
      result.current.addRow();
    });
    act(() => result.current.setAmount(1, 90));
    expect(result.current.total).toBe(135000);
  });

  it("FPA-258: validating sends every row to the backend, then accepts the split", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({ success: true, data: null });
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));
    act(() => result.current.setAmount(0, 135));

    await act(async () => {
      await result.current.validate();
    });

    const parts = [{ procedure_date: "2026-09-01", billed_amount: 135000 }];
    expect(gateway.checkSplitIntoProcedures).toHaveBeenCalledWith(LINE, parts);
    expect(onAccept).toHaveBeenCalledWith(parts);
  });

  it("PDM-076: a refused split shows the total's and each row's messages, accepts nothing", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
      success: false,
      error: { code: "SplitInvalid", reasons: ["TotalMismatch"], parts: [[], ["DateOutOfRange"]] },
    });
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));
    act(() => result.current.addRow());

    await act(async () => {
      await result.current.validate();
    });

    expect(result.current.errors.split).toBe("fund-payment-match:split.errors.total_mismatch");
    expect(result.current.errors.parts[1]?.date).toBe(
      "fund-payment-match:split.errors.date_out_of_range",
    );
    expect(onAccept).not.toHaveBeenCalled();
  });

  it("PDM-077: editing a row's date clears that date's message only", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
      success: false,
      error: {
        code: "SplitInvalid",
        reasons: [],
        parts: [["DateOutOfRange", "AmountEmpty"]],
      },
    });
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));
    await act(async () => {
      await result.current.validate();
    });

    act(() => result.current.setDate(0, "2026-09-04"));

    expect(result.current.errors.parts[0]).toEqual({
      amount: "fund-payment-match:split.errors.amount_empty",
    });
  });

  it("PDM-073: a row added is at the line's start date with no amount", () => {
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));
    act(() => result.current.setDate(0, "2026-09-04"));
    act(() => result.current.addRow());
    expect(result.current.rows[1]).toEqual({ date: "2026-09-01", amount: null });
  });

  it("PDM-077: a row added clears no message, an amount edit clears its own", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
      success: false,
      error: {
        code: "SplitInvalid",
        reasons: ["TotalMismatch"],
        parts: [["DateOutOfRange", "AmountEmpty"]],
      },
    });
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));
    await act(async () => {
      await result.current.validate();
    });
    const said = result.current.errors;

    act(() => result.current.addRow());
    expect(result.current.errors).toEqual(said);

    act(() => result.current.setAmount(0, 10));
    expect(result.current.errors.parts[0]).toEqual({
      date: "fund-payment-match:split.errors.date_out_of_range",
    });
  });

  it("PDM-077: an amount edit clears the total's message, a removed row every message", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
      success: false,
      error: { code: "SplitInvalid", reasons: ["TotalMismatch"], parts: [["DateOutOfRange"], []] },
    });
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));
    act(() => result.current.addRow());
    await act(async () => {
      await result.current.validate();
    });

    act(() => result.current.setAmount(1, 10));
    expect(result.current.errors.split).toBeUndefined();
    expect(result.current.errors.parts[0]?.date).toBeTruthy();

    act(() => result.current.removeRow(1));
    expect(result.current.errors).toEqual({ parts: [] });
    expect(result.current.rows).toHaveLength(1);
  });

  it("PDM-076: a failure that is not a split refusal goes to the snackbar", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });
    const { result } = renderHook(() => useSplitEditor(LINE, onAccept));

    await act(async () => {
      await result.current.validate();
    });

    expect(toastService.show).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.errors).toEqual({ parts: [] });
    expect(onAccept).not.toHaveBeenCalled();
  });
});
