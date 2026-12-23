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
            procedure_count: 3,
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
});
