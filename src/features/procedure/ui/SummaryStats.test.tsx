/// <reference types="vitest/globals" />

import { act, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import type { ProcedureStatistics } from "@/bindings";
import { makeProcedureRow } from "@/tests/procedure.factory";
import * as gateway from "../api/gateway";
import { SummaryStats } from "./SummaryStats";

const mockToastShow = vi.hoisted(() => vi.fn());

vi.mock("../api/gateway");
vi.mock("@/ui/components/snackbar/toastService", () => ({
  toastService: { showSilently: mockToastShow },
}));

const statistics = (overrides?: Partial<ProcedureStatistics>): ProcedureStatistics => ({
  patient_count: 2,
  procedure_count: 4,
  billed_total: 250_000,
  received_total: 140_000,
  awaited_total: 110_000,
  ...overrides,
});

const rows = (...ids: string[]) => ids.map((id) => makeProcedureRow({ id, rowId: id }));

const text = (part: string) =>
  document.getElementById(`procedure-summary-${part}`)?.textContent ?? "";

describe("SummaryStats (PRO-060)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  test("shows the five statistics the backend answers for the rows shown", async () => {
    vi.mocked(gateway.getProcedureStatistics).mockResolvedValue({
      success: true,
      data: statistics(),
    });

    render(<SummaryStats rows={rows("a", "b")} />);

    await waitFor(() => expect(text("patients")).toBe("2"));
    expect(gateway.getProcedureStatistics).toHaveBeenCalledWith(["a", "b"]);
    expect(text("procedures")).toBe("4");
    expect(text("billed")).toContain("250");
    expect(text("received")).toContain("140");
    expect(text("awaited")).toContain("110");
  });

  test("reads again when a filter shows other rows; a late answer for the first is dropped", async () => {
    let answerFirst!: (v: { success: true; data: ProcedureStatistics }) => void;
    vi.mocked(gateway.getProcedureStatistics)
      .mockReturnValueOnce(new Promise((resolve) => (answerFirst = resolve)))
      .mockResolvedValueOnce({ success: true, data: statistics({ patient_count: 1 }) });
    const { rerender } = render(<SummaryStats rows={rows("a", "b")} />);

    rerender(<SummaryStats rows={rows("a")} />);
    await waitFor(() => expect(text("patients")).toBe("1"));
    await act(async () => answerFirst({ success: true, data: statistics() }));

    expect(text("patients")).toBe("1");
  });

  test("reads again when a procedure changes, the same rows shown", async () => {
    vi.mocked(gateway.getProcedureStatistics)
      .mockResolvedValueOnce({ success: true, data: statistics() })
      .mockResolvedValueOnce({ success: true, data: statistics({ awaited_total: 95_000 }) });
    render(<SummaryStats rows={rows("a")} />);
    await waitFor(() => expect(text("awaited")).toContain("110"));

    act(() => {
      window.dispatchEvent(new Event("procedure_updated"));
    });

    await waitFor(() => expect(text("awaited")).toContain("95"));
  });

  test("keeps the figures when a refresh of the same rows fails, and says so", async () => {
    vi.mocked(gateway.getProcedureStatistics)
      .mockResolvedValueOnce({ success: true, data: statistics() })
      .mockResolvedValueOnce({ success: false, error: { code: "DatabaseError" } });
    render(<SummaryStats rows={rows("a")} />);
    await waitFor(() => expect(text("patients")).toBe("2"));

    act(() => {
      window.dispatchEvent(new Event("procedure_updated"));
    });

    await waitFor(() => expect(mockToastShow).toHaveBeenCalledWith("error", expect.any(String)));
    expect(text("patients")).toBe("2");
  });

  test("shows no figure of other rows when the read fails, and says so", async () => {
    vi.mocked(gateway.getProcedureStatistics)
      .mockResolvedValueOnce({ success: true, data: statistics() })
      .mockResolvedValueOnce({ success: false, error: { code: "DatabaseError" } });
    const { rerender } = render(<SummaryStats rows={rows("a", "b")} />);
    await waitFor(() => expect(text("patients")).toBe("2"));

    rerender(<SummaryStats rows={rows("a")} />);

    await waitFor(() => expect(text("patients")).toBe("—"));
    expect(text("awaited")).toContain("—");
    expect(mockToastShow).toHaveBeenCalledWith("error", expect.any(String));
    expect(screen.queryByText("2")).toBeNull();
  });
});
