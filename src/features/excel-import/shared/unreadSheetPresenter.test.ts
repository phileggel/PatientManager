import { describe, expect, it } from "vitest";
import { formatUnreadSheet, refusalKey } from "./unreadSheetPresenter";

describe("formatUnreadSheet (EXI-220)", () => {
  it("names the two or three sheets of a month, or the one without a header row", () => {
    expect(formatUnreadSheet({ code: "SeveralSheets", names: ["Jan", "Janvier"] })).toEqual({
      key: "excel-import:parsing_report.two_sheets",
      params: { first: "Jan", second: "Janvier" },
    });
    expect(
      formatUnreadSheet({ code: "SeveralSheets", names: ["Sep", "Sept", "Septembre"] }),
    ).toEqual({
      key: "excel-import:parsing_report.three_sheets",
      params: { first: "Sep", second: "Sept", third: "Septembre" },
    });
    expect(formatUnreadSheet({ code: "NoHeaderRow", name: "Mars" })).toEqual({
      key: "excel-import:parsing_report.no_header_row",
      params: { name: "Mars" },
    });
  });
});

describe("refusalKey (EXI-210)", () => {
  it("counts the sheets of the month refused for them", () => {
    const refused = { sheet: "Sep", reason: "SeveralSheets" as const };
    const unread = (names: string[]) => [
      { month: "Jan", reason: { code: "NoHeaderRow" as const, name: "Jan" } },
      { month: "Sep", reason: { code: "SeveralSheets" as const, names } },
    ];
    expect(refusalKey(refused, unread(["Sep", "Sept"]))).toBe(
      "excel-import:result.refused_two_sheets",
    );
    expect(refusalKey(refused, unread(["Sep", "Sept", "Septembre"]))).toBe(
      "excel-import:result.refused_three_sheets",
    );
  });
});
