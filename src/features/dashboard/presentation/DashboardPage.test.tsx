import { render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { makeMonthlyTable, makeYearMetrics } from "@/tests/dashboard.factory";
import { readYearlyMetrics } from "../gateway";
import DashboardPage from "./DashboardPage";

vi.mock("../gateway", () => ({ readYearlyMetrics: vi.fn() }));

/** The texts of a table's row, found by its first cell. */
async function rowOf(title: string, first: string) {
  const table = await screen.findByRole("table", { name: title });
  const row = within(table)
    .getAllByRole("row")
    .find((r) => r.firstElementChild?.textContent === first);
  return [...(row?.children ?? [])].map((cell) => cell.textContent?.replace(/\s/g, " "));
}

describe("DashboardPage", () => {
  it("#910: announces that the dashboard could not be read", async () => {
    vi.mocked(readYearlyMetrics).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });
    render(<DashboardPage />);

    expect(await screen.findByRole("alert")).toHaveTextContent("Failed to load dashboard data");
  });

  it("welcomes the user when no year has a figure", async () => {
    vi.mocked(readYearlyMetrics).mockResolvedValue({
      success: true,
      data: { categories: [], years: [] },
    });
    render(<DashboardPage />);

    expect(await screen.findByText(/Welcome/)).toBeInTheDocument();
  });

  it("#426: shows the year's figures, its categories by name, the nameless one in words", async () => {
    vi.mocked(readYearlyMetrics).mockResolvedValue({
      success: true,
      data: {
        categories: [null, "Advice", "Visit"],
        years: [
          makeYearMetrics({
            year: 2026,
            procedures: makeMonthlyTable(
              3,
              { 2: { patient_count: 2, procedure_count: 3, amounts: [1_000, 20_000, 300_000] } },
              2,
            ),
          }),
        ],
      },
    });
    render(<DashboardPage />);

    const names = (await rowOf("Procedures 2026", "Month")).slice(3, 6);
    expect(names).toEqual(["Advice", "Uncategorized", "Visit"]);
    expect(await rowOf("Procedures 2026", "Feb")).toEqual([
      "Feb",
      "2",
      "3",
      "€20.00",
      "€1.00",
      "€300.00",
      "€321.00",
    ]);
    expect(await rowOf("Procedures 2026", "Total")).toEqual([
      "Total",
      "2",
      "3",
      "€20.00",
      "€1.00",
      "€300.00",
      "€321.00",
    ]);

    // The year before has nothing: its table is there, empty.
    expect(await rowOf("Procedures 2025", "Total")).toEqual([
      "Total",
      "0",
      "0",
      "—",
      "—",
      "—",
      "€0.00",
    ]);
  });

  it("DSH-013: totals the payments in their own table, whatever the procedures of the year", async () => {
    vi.mocked(readYearlyMetrics).mockResolvedValue({
      success: true,
      data: {
        categories: ["Visit"],
        years: [
          makeYearMetrics({
            procedures: makeMonthlyTable(1, {
              3: { patient_count: 1, procedure_count: 4, amounts: [200_000] },
            }),
            payments: makeMonthlyTable(
              1,
              {
                1: { patient_count: 2, procedure_count: 2, amounts: [100_000] },
                2: { patient_count: 1, procedure_count: 1, amounts: [50_000] },
              },
              2,
            ),
          }),
        ],
      },
    });
    render(<DashboardPage />);

    expect((await rowOf("Payments 2026", "Total")).slice(0, 3)).toEqual(["Total", "2", "3"]);
    expect((await rowOf("Procedures 2026", "Total"))[2]).toBe("4");
  });

  it("DSH-014: writes the negative amount of a month and of a category, not a dash", async () => {
    vi.mocked(readYearlyMetrics).mockResolvedValue({
      success: true,
      data: {
        categories: ["Advice", "Visit"],
        years: [
          makeYearMetrics({
            payments: makeMonthlyTable(2, {
              1: { patient_count: 1, procedure_count: 1, amounts: [0, 50_000] },
              2: { patient_count: 0, procedure_count: 0, amounts: [-30_000, 0] },
            }),
          }),
        ],
      },
    });
    render(<DashboardPage />);

    expect(await rowOf("Payments 2026", "Feb")).toEqual([
      "Feb",
      "0",
      "0",
      "-€30.00",
      "—",
      "-€30.00",
    ]);
    expect((await rowOf("Payments 2026", "Total")).slice(2)).toEqual([
      "1",
      "-€30.00",
      "€50.00",
      "€20.00",
    ]);
  });
});
