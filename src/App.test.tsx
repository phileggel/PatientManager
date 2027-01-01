import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ParseExcelResponse, StartupFailure } from "@/bindings";

const getStartupFailure = vi.hoisted(() => vi.fn<() => Promise<StartupFailure | null>>());
const pickExcelFilePath = vi.hoisted(() => vi.fn<() => Promise<string | null>>());
vi.mock("@/features/shell/gateway", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/features/shell/gateway")>()),
  getStartupFailure,
  pickExcelFilePath,
}));

const parseExcelFile = vi.hoisted(() => vi.fn());
const readExcelSheetsToImport = vi.hoisted(() => vi.fn());
vi.mock("@/features/excel-import/api/gateway", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/features/excel-import/api/gateway")>()),
  parseExcelFile,
  readExcelSheetsToImport,
}));

// The page opened at start-up is another suite's, and reads the backend.
vi.mock("@/features/dashboard/presentation/DashboardPage", () => ({ default: () => null }));

import App from "./App";

describe("Initial Rendering", () => {
  beforeEach(() => {
    getStartupFailure.mockReset();
  });

  it("should render without crashing (no white screen)", async () => {
    getStartupFailure.mockResolvedValue(null);

    const { container } = render(<App />);

    await waitFor(() => expect(container.innerHTML).not.toBe(""));
    expect(container.firstChild).toBeInTheDocument();
    expect(document.getElementById("startup-failure-page")).toBeNull();
  });

  it("test_dgr_040_a_failed_start_up_opens_the_failure_page_alone", async () => {
    getStartupFailure.mockResolvedValue({
      stage: "migration",
      migration_version: 20261114,
      migration_description: "fund group one bank entry",
      cause: "UNIQUE constraint failed: link.group_id",
      backup_taken: true,
    });

    render(<App />);

    await waitFor(() =>
      expect(document.getElementById("startup-failure-page")).toBeInTheDocument(),
    );
    expect(screen.getByText("UNIQUE constraint failed: link.group_id")).toBeInTheDocument();
  });
});

describe("A second workbook, chosen while the import page is open (#1154)", () => {
  /** A workbook whose only sheet is `sheet`: the page's first step lists it. */
  const workbook = (sheet: string): ParseExcelResponse => ({
    patients: [],
    funds: [],
    procedures: [
      {
        source_row: 5,
        patient_name: "Claire Exemple",
        patient_temp_id: "patient-1",
        fund_temp_id: null,
        procedure_type_tmp_id: "type-1",
        amount: 25000,
        procedure_date: "2026-01-12",
        sheet_month: sheet,
        payment_method: null,
        confirmed_payment_date: null,
        paid_amount: null,
        awaited_amount: null,
      },
    ],
    sheets: [sheet],
    patients_listed: true,
    row_ssns: [],
    total_records: 1,
    parsing_issues: { skipped_rows: [], missing_sheets: [], unread_sheets: [] },
  });

  const sheetOffered = (sheet: string) => document.getElementById(`sheet-selection-sheet-${sheet}`);

  const chooseWorkbook = async (path: string, sheet: string) => {
    pickExcelFilePath.mockResolvedValueOnce(path);
    parseExcelFile.mockResolvedValueOnce({ success: true, data: workbook(sheet) });
    readExcelSheetsToImport.mockResolvedValueOnce({
      success: true,
      data: {
        sheets: [{ sheet, refused: null, procedures_to_delete: 0 }],
        procedures_to_delete: 0,
      },
    });
    await userEvent.click(document.getElementById("nav-import") as HTMLElement);
    await userEvent.click(document.getElementById("import-card-excel") as HTMLElement);
  };

  it.each([
    ["another file", "/invented/second.xlsx"],
    ["the same file, corrected", "/invented/first.xlsx"],
  ])("%s is read, and the page starts again from it", async (_case, second) => {
    getStartupFailure.mockResolvedValue(null);
    render(<App />);
    await waitFor(() => expect(document.getElementById("nav-import")).toBeInTheDocument());
    await chooseWorkbook("/invented/first.xlsx", "Jan");
    await waitFor(() => expect(sheetOffered("Jan")).toBeInTheDocument());

    await chooseWorkbook(second, "Fév");

    await waitFor(() => expect(sheetOffered("Fév")).toBeInTheDocument());
    expect(sheetOffered("Jan")).toBeNull();
    expect(parseExcelFile).toHaveBeenLastCalledWith(second);
  });
});
