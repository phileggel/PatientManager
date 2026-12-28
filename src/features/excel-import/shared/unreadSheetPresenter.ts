import type { RefusedSheet, RefusedSheetReason, UnreadSheet, UnreadSheetReason } from "@/bindings";

/** EXI-220 — why no row of a month was read. A month has two or three accepted names. */
export function formatUnreadSheet(reason: UnreadSheetReason): {
  key: string;
  params: Record<string, string>;
} {
  if (reason.code === "NoHeaderRow") {
    return { key: "excel-import:parsing_report.no_header_row", params: { name: reason.name } };
  }
  const [first = "", second = "", third] = reason.names;
  return third === undefined
    ? { key: "excel-import:parsing_report.two_sheets", params: { first, second } }
    : { key: "excel-import:parsing_report.three_sheets", params: { first, second, third } };
}

/** EXI-168 — why the month of a sheet will not be imported. A sheet the user selects has rows,
 * so it was read: of the reasons, only a blocked month and rows all refused concern it. */
export function sheetRefusalKey(reason: RefusedSheetReason): string {
  return reason === "MonthBlocked"
    ? "excel-import:sheet_selection.will_refuse_month_blocked"
    : "excel-import:sheet_selection.will_refuse_no_accepted_row";
}

/** EXI-210 — why a month was left as it was. */
export function refusalKey({ sheet, reason }: RefusedSheet, unreadSheets: UnreadSheet[]): string {
  switch (reason) {
    case "MonthBlocked":
      return "excel-import:result.refused_month_blocked";
    case "NoAcceptedRow":
      return "excel-import:result.refused_no_accepted_row";
    case "NoHeaderRow":
      return "excel-import:result.refused_no_header_row";
    case "SeveralSheets": {
      const unread = unreadSheets.find(({ month }) => month === sheet)?.reason;
      return unread?.code === "SeveralSheets" && unread.names.length > 2
        ? "excel-import:result.refused_three_sheets"
        : "excel-import:result.refused_two_sheets";
    }
  }
}
