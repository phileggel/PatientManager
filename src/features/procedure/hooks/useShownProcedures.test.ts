import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { makeProcedureRow } from "@/tests/procedure.factory";
import { useShownProcedures } from "./useShownProcedures";

vi.mock("../api/gateway", () => ({
  getUnpaidProcedures: vi.fn(),
  getWrittenOffProcedures: vi.fn(),
}));

const referenceData = { patients: [], funds: [], procedureTypes: [] } as never;
// The years offered: 2024, the one before the oldest procedure's, to 2026, the current one.
const rows = [makeProcedureRow({ procedureDate: "2025-06-10" })];

function open(month: number, year: number) {
  sessionStorage.setItem("procedureSelectedMonth", String(month));
  sessionStorage.setItem("procedureSelectedYear", String(year));
  return renderHook(() => useShownProcedures(rows, 0, referenceData)).result;
}

describe("PRC-017 — the month before, the month after", () => {
  beforeEach(() => {
    sessionStorage.clear();
    vi.useFakeTimers({ now: new Date("2026-12-15T12:00:00") });
  });
  afterEach(() => vi.useRealTimers());

  it("goes from December to January and back, across the years", () => {
    const shown = open(12, 2024);

    act(() => shown.current.filters.onMonthShown(shown.current.filters.nextMonth as never));
    expect(shown.current.filters).toMatchObject({ selectedMonth: 1, selectedYear: 2025 });
    expect(shown.current.filters.nextMonth).toEqual({ month: 2, year: 2025 });

    act(() => shown.current.filters.onMonthShown(shown.current.filters.previousMonth as never));
    expect(shown.current.filters).toMatchObject({ selectedMonth: 12, selectedYear: 2024 });
  });

  it("offers no month beyond the years of the list", () => {
    expect(open(1, 2024).current.filters.previousMonth).toBeNull();
    expect(open(12, 2026).current.filters.nextMonth).toBeNull();
  });
});
