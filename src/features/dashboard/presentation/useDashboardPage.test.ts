import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { YearlyMetrics } from "@/bindings";
import { makeYearMetrics } from "@/tests/dashboard.factory";
import { toastService } from "@/ui/components/snackbar";
import { readYearlyMetrics } from "../gateway";

import { useDashboardPage } from "./useDashboardPage";

vi.mock("../gateway", () => ({ readYearlyMetrics: vi.fn() }));

const mockRead = vi.mocked(readYearlyMetrics);
const figures = (...years: number[]): { success: true; data: YearlyMetrics } => ({
  success: true,
  data: { categories: ["Care"], years: years.map((year) => makeYearMetrics({ year })) },
});

async function loaded() {
  const { result } = renderHook(() => useDashboardPage());
  await waitFor(() => expect(result.current.loading).toBe(false));
  return result;
}

describe("useDashboardPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.spyOn(toastService, "show").mockImplementation(() => {});
  });

  it("shows the latest year first, beside the one before", async () => {
    mockRead.mockResolvedValue(figures(2026, 2025, 2023));

    const result = await loaded();

    expect(result.current.availableYears).toEqual([2026, 2025, 2023]);
    expect(result.current.selected?.year).toBe(2026);
    expect(result.current.previous?.year).toBe(2025);
    expect(result.current.error).toBeNull();
  });

  it("changes year without another read; a year with nothing is not in the figures", async () => {
    mockRead.mockResolvedValue(figures(2026, 2025, 2023));
    const result = await loaded();

    act(() => result.current.setSelectedYear(2023));

    expect(result.current.selected?.year).toBe(2023);
    expect(result.current.previous).toBeUndefined();
    expect(mockRead).toHaveBeenCalledTimes(1);
  });

  it("#910: says that the dashboard could not be read, never the error's code", async () => {
    mockRead.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });

    const result = await loaded();

    expect(result.current.error).toBe("Failed to load dashboard data");
    expect(result.current.selectedYear).toBeNull();
  });

  it("reads again when a procedure changes, and keeps the year shown", async () => {
    mockRead.mockResolvedValue(figures(2025));
    const result = await loaded();

    mockRead.mockResolvedValue(figures(2026, 2025));
    act(() => window.dispatchEvent(new Event("procedure_updated")));

    await waitFor(() => expect(result.current.availableYears).toEqual([2026, 2025]));
    expect(result.current.selectedYear).toBe(2025);
  });

  it("keeps the figures shown and says so when they cannot be read again", async () => {
    mockRead.mockResolvedValue(figures(2025));
    const result = await loaded();

    mockRead.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });
    act(() => window.dispatchEvent(new Event("procedure_updated")));

    await waitFor(() =>
      expect(toastService.showSilently).toHaveBeenCalledWith(
        "error",
        "Failed to refresh dashboard data",
      ),
    );
    expect(result.current.selected?.year).toBe(2025);
    expect(result.current.error).toBeNull();
  });
});
