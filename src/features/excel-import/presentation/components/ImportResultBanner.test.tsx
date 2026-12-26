import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { ImportExecutionResult } from "@/bindings";
import { ImportResultBanner } from "./ImportResultBanner";

const result: ImportExecutionResult = {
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
        result={{
          ...result,
          procedures_skipped: 14,
          refused_sheets: [{ sheet: "Jan", reason: "NoAcceptedRow" }],
        }}
      />,
    );

    expect(screen.getByText("No month imported")).toBeInTheDocument();
    expect(screen.getByText("January refused: no row accepted")).toBeInTheDocument();
    expect(screen.getByText("14 skipped")).toBeInTheDocument();
    expect(screen.queryByText(/deleted before reimport/)).not.toBeInTheDocument();
  });

  it("exi-s2 is a success when every selected month was imported, skipped rows or not", () => {
    render(
      <ImportResultBanner
        result={{
          ...result,
          months_imported: 1,
          procedures_created: 1,
          procedures_deleted: 14,
          procedures_skipped: 13,
        }}
      />,
    );

    expect(screen.getByText("Import completed successfully!")).toBeInTheDocument();
    expect(screen.getByText("14 deleted before reimport")).toBeInTheDocument();
    expect(screen.getByText("13 skipped")).toBeInTheDocument();
    expect(screen.queryByText(/refused/)).not.toBeInTheDocument();
  });

  it("exi-s3 says the import is partial and names the month its write-off blocks", () => {
    render(
      <ImportResultBanner
        result={{
          ...result,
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

  it("is a success for a file with no monthly sheet", () => {
    render(<ImportResultBanner result={result} />);

    expect(screen.getByText("Import completed successfully!")).toBeInTheDocument();
  });

  it("exi-s25, exi-s26 names the months it did not read, and why", () => {
    render(
      <ImportResultBanner
        result={{
          ...result,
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
