// Tests for the unified import report (ParsingReportModal).
//
// Per EXI-220 (amended) + EXI-290: parse-time skips and execute-time skips
// share a single flat table with columns Sheet | Row | Reason. The pipeline
// origin is not surfaced separately in the UI.
import { render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import "@/i18n/config";
import i18n from "i18next";
import type { SkippedRow } from "@/bindings";
import { ParsingReportModal } from "./ParsingReportModal";

const skippedRows: SkippedRow[] = [
  {
    sheet: "Jan",
    row_number: 5,
    patient_name: "Claire Exemple",
    reason: { code: "InvalidProcedureDate", value: "31/12/2026" },
  },
  {
    sheet: "Fév",
    row_number: 12,
    patient_name: null,
    reason: { code: "DateOutsideSheetMonth", date: "2026-01-15" },
  },
];

const emptyReport = { blocked_months: [], missing_sheets: [], unread_sheets: [], skipped_rows: [] };
const defaultProps = { isOpen: true, onClose: () => {}, report: emptyReport };

beforeEach(async () => {
  await i18n.changeLanguage("en");
});

describe("ParsingReportModal — unified title", () => {
  it("uses the unified title `Import report`", () => {
    render(<ParsingReportModal {...defaultProps} />);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.queryByText("Parsing Report")).not.toBeInTheDocument();
    expect(screen.getByText("Import report")).toBeInTheDocument();
  });
});

describe("ParsingReportModal — unified skipped-rows table", () => {
  it("renders execute-time skipped rows when only execute skips are present", () => {
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{ ...emptyReport, skipped_rows: skippedRows }}
      />,
    );
    // Section heading carries the merged count
    expect(screen.getByText(/skipped rows \(2\)/i)).toBeInTheDocument();
    // Each reason code is translated through the FE i18n pipeline (en here),
    // carrying the offending cell value as a param.
    expect(screen.getByText("Invalid procedure date: '31/12/2026'")).toBeInTheDocument();
    expect(
      screen.getByText("Procedure date 2026-01-15 does not match the sheet month"),
    ).toBeInTheDocument();
  });

  it("exi-220 gives the patient's name typed in the row, and a dash without one", () => {
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{ ...emptyReport, skipped_rows: skippedRows }}
      />,
    );

    expect(screen.getByRole("columnheader", { name: "Patient" })).toBeInTheDocument();
    const named = screen.getByText("5").closest("tr") as HTMLElement;
    expect(within(named).getByText("Claire Exemple")).toBeInTheDocument();
    const unnamed = screen.getByText("12").closest("tr") as HTMLElement;
    expect(within(unnamed).getByText("—")).toBeInTheDocument();
  });

  it("displays source row numbers as cell values", () => {
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{ ...emptyReport, skipped_rows: skippedRows }}
      />,
    );
    // Row numbers 5 and 12 in the Row column
    expect(screen.getByText("5")).toBeInTheDocument();
    expect(screen.getByText("12")).toBeInTheDocument();
  });

  it("renders sheet names inline as a column (no tabs)", () => {
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{ ...emptyReport, skipped_rows: skippedRows }}
      />,
    );
    // No tab buttons — sheets appear as inline cells in the table
    expect(screen.queryByRole("button", { name: /jan/i })).not.toBeInTheDocument();
    // Sheet cells visible
    const sheetCells = screen.getAllByRole("cell");
    const jansheet = sheetCells.find((c) => c.textContent === "Jan");
    const fevsheet = sheetCells.find((c) => c.textContent === "Fév");
    expect(jansheet).toBeDefined();
    expect(fevsheet).toBeDefined();
  });

  it("renders the Sheet | Row | Reason header row", () => {
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{ ...emptyReport, skipped_rows: skippedRows }}
      />,
    );
    expect(screen.getByRole("columnheader", { name: /sheet/i })).toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: /^row$/i })).toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: /reason/i })).toBeInTheDocument();
  });

  it("shows the lines in the order the backend gives them", () => {
    const [first, second] = skippedRows as [SkippedRow, SkippedRow];
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{ ...emptyReport, skipped_rows: [second, first] }}
      />,
    );
    const lines = screen.getAllByRole("row").slice(1);
    expect(lines.map((line) => line.textContent?.slice(0, 3))).toEqual(["Fév", "Jan"]);
  });

  it("renders the no-issues banner when both lists are empty", () => {
    render(<ParsingReportModal {...defaultProps} />);
    expect(screen.getByText(/no parsing issues detected/i)).toBeInTheDocument();
    // Table heading must NOT appear
    expect(screen.queryByText(/skipped rows \(/i)).not.toBeInTheDocument();
  });
});

describe("ParsingReportModal — missing sheets", () => {
  it("displays missing sheets with the same name as the sheet-selection step (no duplicate label)", () => {
    const report = { ...emptyReport, missing_sheets: ["Juin", "Juil", "Août"] };
    render(<ParsingReportModal {...defaultProps} report={report} />);
    // Each entry rendered ONCE via t("sheet_selection.sheets.${sheet}") — no canonical+full pair
    expect(screen.getByText("June")).toBeInTheDocument();
    expect(screen.getByText("July")).toBeInTheDocument();
    expect(screen.getByText("August")).toBeInTheDocument();
    // The canonical short forms must not appear as separate adjacent labels
    expect(screen.queryByText("Juin")).not.toBeInTheDocument();
    expect(screen.queryByText("Juil")).not.toBeInTheDocument();
  });
});

describe("ParsingReportModal — blocked months (EXI-220)", () => {
  it("exi-s5 counts the blocked months and shows each, before the skipped rows", () => {
    const month = (sheet: string, iso: string) => ({ sheet, month: iso, procedures: [] });
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{
          ...emptyReport,
          skipped_rows: skippedRows,
          blocked_months: [month("Jan", "2026-01"), month("Fév", "2026-02")],
        }}
      />,
    );

    expect(screen.getByText("Blocked months:").parentElement).toHaveTextContent(
      "Blocked months: 2",
    );
    const titles = screen.getAllByRole("heading", { level: 3 }).map((title) => title.textContent);
    expect(titles).toEqual([
      "Import report",
      "Summary",
      "January 2026 blocked by 0 procedures",
      "February 2026 blocked by 0 procedures",
      "Skipped Rows (2)",
    ]);
  });

  it("reports an issue when a blocked month is the only one", () => {
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{
          ...emptyReport,
          blocked_months: [{ sheet: "Jan", month: "2026-01", procedures: [] }],
        }}
      />,
    );

    expect(screen.queryByText(/No parsing issues detected/)).not.toBeInTheDocument();
  });
});

describe("ParsingReportModal — the sheets not read", () => {
  it("exi-s25, exi-s26 names each month, its sheets and what to correct", () => {
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{
          ...emptyReport,
          unread_sheets: [
            { month: "Jan", reason: { code: "SeveralSheets", names: ["Jan", "Janvier"] } },
            { month: "Mars", reason: { code: "NoHeaderRow", name: "Mars" } },
          ],
        }}
      />,
    );

    const section = screen.getByRole("region", { name: "Sheets not read (2)" });
    const rows = within(section).getAllByRole("row").slice(1);
    expect(
      rows.map((row) =>
        within(row)
          .getAllByRole("cell")
          .map((c) => c.textContent),
      ),
    ).toEqual([
      ["January", "Two sheets for this month: “Jan” and “Janvier”. Keep only one."],
      ["March", "Sheet “Mars”: the row of the titles CAISSE, TARIF and DATE was not found."],
    ]);
    expect(screen.queryByText(/No parsing issues/)).not.toBeInTheDocument();
  });

  it("exi-s27, exi-s28 gives an amount paid it cannot read, and each column not read", () => {
    render(
      <ParsingReportModal
        {...defaultProps}
        report={{
          ...emptyReport,
          skipped_rows: [
            {
              sheet: "Mars",
              row_number: 1,
              patient_name: null,
              reason: { code: "ColumnNotRead", title: "T" },
            },
            {
              sheet: "Mars",
              row_number: 1,
              patient_name: null,
              reason: { code: "ColumnNotRead", title: "Versé" },
            },
            {
              sheet: "Mars",
              row_number: 9,
              patient_name: "Hugo Exemple",
              reason: { code: "InvalidPaidAmount", value: "45,50" },
            },
          ],
        }}
      />,
    );

    expect(screen.getByText("Column 'T' not found: it was not read")).toBeInTheDocument();
    expect(screen.getByText("Column 'Versé' not found: it was not read")).toBeInTheDocument();
    expect(screen.getByText("Invalid amount paid: '45,50'")).toBeInTheDocument();
  });
});
