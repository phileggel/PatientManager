import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ImportExecutionResult } from "@/bindings";
import { ImportResultBanner } from "./ImportResultBanner";

const result: ImportExecutionResult = {
  outcome: "Complete",
  left_out: { months: 0, lines: 0, columns: 0 },
  patients_created: 1,
  patients_reused: 11,
  funds_created: 0,
  funds_reused: 3,
  procedures_created: 0,
  procedures_skipped: 0,
  procedures_deleted: 0,
  months_imported: 0,
  refused_sheets: [],
  blocked_months: [],
  missing_sheets: [],
  unread_sheets: [],
  skipped_rows: [],
};

describe("ImportResultBanner (EXI-210)", () => {
  it("exi-s1 says no month was imported, and why", () => {
    render(
      <ImportResultBanner
        onViewReport={vi.fn()}
        result={{
          ...result,
          outcome: "NoMonthImported",
          left_out: { months: 1, lines: 14, columns: 0 },
          procedures_skipped: 14,
          refused_sheets: [{ sheet: "Jan", reason: "NoAcceptedRow" }],
        }}
      />,
    );

    expect(screen.getByText("No month imported")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent(
      "1 month was not imported.14 rows were not imported.The report says where, and why.",
    );
    expect(screen.getByText("January refused: no row accepted")).toBeInTheDocument();
    expect(screen.getByText("14 skipped")).toBeInTheDocument();
    expect(screen.queryByText(/deleted before reimport/)).not.toBeInTheDocument();
  });

  it("exi-s2 says the import is partial when it left rows out, and how many", () => {
    render(
      <ImportResultBanner
        onViewReport={vi.fn()}
        result={{
          ...result,
          outcome: "Partial",
          left_out: { months: 0, lines: 13, columns: 0 },
          months_imported: 1,
          procedures_created: 1,
          procedures_deleted: 14,
          procedures_skipped: 13,
        }}
      />,
    );

    expect(screen.getByText("Import partially completed")).toBeInTheDocument();
    expect(screen.getByText("13 rows were not imported.")).toBeInTheDocument();
    expect(screen.queryByText(/months? w/)).not.toBeInTheDocument();
    expect(screen.getByText("14 deleted before reimport")).toBeInTheDocument();
    expect(screen.getByText("13 skipped")).toBeInTheDocument();
    expect(screen.queryByText(/refused/)).not.toBeInTheDocument();
  });

  it("exi-s3 says the import is partial and names the month its write-off blocks", () => {
    render(
      <ImportResultBanner
        onViewReport={vi.fn()}
        result={{
          ...result,
          outcome: "Partial",
          left_out: { months: 1, lines: 18, columns: 0 },
          months_imported: 1,
          procedures_created: 10,
          refused_sheets: [{ sheet: "Fév", reason: "MonthBlocked" }],
        }}
      />,
    );

    expect(screen.getByText("Import partially completed")).toBeInTheDocument();
    expect(
      screen.getByText("February refused: procedures already reconciled, paid or written off"),
    ).toBeInTheDocument();
  });

  it("exi-s28 counts a column it did not read apart from the rows", () => {
    render(
      <ImportResultBanner
        onViewReport={vi.fn()}
        result={{
          ...result,
          outcome: "Partial",
          left_out: { months: 0, lines: 0, columns: 1 },
          months_imported: 1,
        }}
      />,
    );

    expect(screen.getByText("Import partially completed")).toBeInTheDocument();
    expect(screen.getByText("1 column was not read.")).toBeInTheDocument();
    expect(screen.queryByText(/rows? w/)).not.toBeInTheDocument();
  });

  it("is a success, with no notice, for a file with no monthly sheet", () => {
    render(<ImportResultBanner result={result} onViewReport={vi.fn()} />);

    expect(screen.getByText("Import completed successfully!")).toBeInTheDocument();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("exi-s25, exi-s26 names the months it did not read, and why", () => {
    render(
      <ImportResultBanner
        onViewReport={vi.fn()}
        result={{
          ...result,
          outcome: "Partial",
          left_out: { months: 2, lines: 0, columns: 0 },
          months_imported: 1,
          refused_sheets: [
            { sheet: "Jan", reason: "SeveralSheets" },
            { sheet: "Mars", reason: "NoHeaderRow" },
          ],
          unread_sheets: [
            { month: "Jan", reason: { code: "SeveralSheets", names: ["Jan", "Janvier"] } },
            { month: "Mars", reason: { code: "NoHeaderRow", name: "Mars" } },
          ],
        }}
      />,
    );

    expect(screen.getByText("January refused: two sheets for this month")).toBeInTheDocument();
    expect(screen.getByText("March refused: column titles not found")).toBeInTheDocument();
  });
});
