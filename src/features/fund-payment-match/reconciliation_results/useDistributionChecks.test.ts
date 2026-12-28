import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AutoCorrection, ReconciliationMatch } from "@/bindings";

const mockToastShow = vi.hoisted(() => vi.fn());

vi.mock("../gateway", () => ({ checkDistribution: vi.fn() }));
vi.mock("@/ui/components/snackbar/toastService", () => ({
  toastService: { showSilently: mockToastShow },
}));

import * as gateway from "../gateway";
import { useDistributionChecks } from "./useDistributionChecks";

const LINE = 3;
const issues = [
  {
    type: "GroupMatchIssue",
    data: {
      pdf_line: { line_index: LINE, amount: 80000 },
      db_matches: ["a", "b"].map((id) => ({
        procedure_id: id,
        procedure_date: "2026-09-07",
        fund_id: null,
        amount: 40000,
        anomalies: ["AmountMismatch"],
      })),
    },
  },
] as unknown as ReconciliationMatch[];

const typed = (amount: number) =>
  new Map<string, AutoCorrection>([
    ["AmountMismatch-a", { AmountMismatch: { procedure_id: "a", pdf_amount: amount } }],
  ]);
const start = {
  accepted: new Set<string>(),
  corrections: new Map<string, AutoCorrection>(),
  unread: new Set<string>(),
};
const open = () =>
  renderHook(
    ({ accepted, corrections, unread }: typeof start) =>
      useDistributionChecks(issues, accepted, corrections, unread)(LINE),
    { initialProps: start },
  );
const asked = () => vi.mocked(gateway.checkDistribution).mock.calls;

describe("useDistributionChecks (PDM-037)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(gateway.checkDistribution).mockResolvedValue({ success: true, data: true });
  });

  it("asks at each amount and each choice, with what the card shows", async () => {
    const { result, rerender } = open();
    expect(result.current).toBe("waiting");
    await waitFor(() => expect(result.current).toBe("accepted"));

    vi.mocked(gateway.checkDistribution).mockResolvedValue({ success: true, data: false });
    rerender({ ...start, corrections: typed(30000) });
    expect(result.current).toBe("waiting");
    await waitFor(() => expect(result.current).toBe("notAccepted"));

    rerender({ ...start, corrections: typed(30000), accepted: new Set(["AmountMismatch-a"]) });
    await waitFor(() => expect(asked()).toHaveLength(3));

    const others = { procedure_id: "b", amount: 40000, choice: null };
    expect(asked()).toEqual([
      [80000, [{ procedure_id: "a", amount: 40000, choice: null }, others]],
      [80000, [{ procedure_id: "a", amount: 30000, choice: null }, others]],
      [80000, [{ procedure_id: "a", amount: 30000, choice: "Corrected" }, others]],
    ]);
  });

  it("ignores an answer that comes after another amount was typed", async () => {
    let answerFirst!: (answer: { success: true; data: boolean }) => void;
    vi.mocked(gateway.checkDistribution)
      .mockReturnValueOnce(new Promise((resolve) => (answerFirst = resolve)))
      .mockResolvedValueOnce({ success: true, data: false });
    const { result, rerender } = open();
    rerender({ ...start, corrections: typed(30000) });
    await waitFor(() => expect(result.current).toBe("notAccepted"));

    await act(async () => answerFirst({ success: true, data: true }));

    expect(result.current).toBe("notAccepted");
  });

  it("says nothing of a check that fails once the window is closed", async () => {
    let fail!: (reason: Error) => void;
    vi.mocked(gateway.checkDistribution).mockReturnValueOnce(
      new Promise((_, reject) => (fail = reject)),
    );
    const { unmount } = open();

    unmount();
    await act(async () => fail(new Error("too late")));

    expect(mockToastShow).not.toHaveBeenCalled();
  });

  it("asks nothing while an amount cannot be read, and asks again once it can", async () => {
    const { result, rerender } = open();
    await waitFor(() => expect(result.current).toBe("accepted"));

    rerender({ ...start, unread: new Set(["a"]) });
    expect(result.current).toBe("notAccepted");
    expect(asked()).toHaveLength(1);

    // The earlier answer to the same amounts does not stand for the new one.
    vi.mocked(gateway.checkDistribution).mockReturnValueOnce(new Promise(() => {}));
    rerender({ ...start, unread: new Set() });
    await waitFor(() => expect(asked()).toHaveLength(2));
    expect(result.current).toBe("waiting");
  });

  it.each([
    [
      "refused by the backend",
      () => Promise.resolve({ success: false as const, error: { code: "DatabaseError" as const } }),
    ],
    ["lost on the way", () => Promise.reject(new Error("the window lost the backend"))],
  ])("a check %s shows a snackbar and accepts nothing until a change", async (_, failure) => {
    vi.mocked(gateway.checkDistribution).mockImplementationOnce(failure);
    const { result, rerender } = open();
    await waitFor(() => expect(result.current).toBe("notAccepted"));
    expect(mockToastShow).toHaveBeenCalledTimes(1);
    expect(mockToastShow).toHaveBeenCalledWith("error", expect.any(String));

    rerender({ ...start, corrections: typed(50000) });

    await waitFor(() => expect(result.current).toBe("accepted"));
  });
});
