/** The report's Sections 3 and 4: what the import left out, or could not read. */

import type { LeftOutPdfGroup, NoteSection, UnreadPdfGroup } from "@/bindings";
import { formatCurrency, formatShortDate } from "@/ui/format/formatters";
import type { ReadingWarnings } from "./readingWarningsPresenter";

/**
 * FPR-050, FPR-051 — Section 3: one line per group the import left out
 * (FPA-070), in the order of the PDF; `null` when none was, which omits it.
 */
export function buildLeftOutSection(
  groups: readonly LeftOutPdfGroup[],
  locale: string,
  t: (k: string) => string,
): NoteSection | null {
  if (groups.length === 0) return null;
  return {
    heading: t("print.section3.heading"),
    note: t("print.section3.note"),
    rows: groups.map(
      (g) =>
        `${g.fund_label} | ${formatShortDate(g.payment_date, locale)} | ${formatCurrency(g.total_amount, locale)}`,
    ),
  };
}

/** FPR-060 to FPR-063 — Section 4 of the report; `null` omits it (FPR-061). */
export function buildReadingWarningsSection(
  warnings: ReadingWarnings | null,
  unreadGroups: readonly UnreadPdfGroup[],
  locale: string,
  t: (k: string, params?: Record<string, unknown>) => string,
): NoteSection | null {
  if (!warnings && unreadGroups.length === 0) return null;
  const { mismatched, unparsedCount, samples } = warnings ?? {
    mismatched: [],
    unparsedCount: 0,
    samples: [],
  };
  const unread =
    unreadGroups.length > 0
      ? [
          t("print.section4.unread", { count: unreadGroups.length }),
          ...unreadGroups.map((g) =>
            t("print.section4.unread_row", {
              fund: g.fund_label,
              date: formatShortDate(g.payment_date, locale),
              stated: formatCurrency(g.total_amount, locale),
            }),
          ),
        ]
      : [];
  const groups = mismatched.map((g) =>
    t("print.section4.mismatched_row", {
      fund: g.fundLabel,
      date: formatShortDate(g.paymentDate, locale),
      stated: formatCurrency(g.statedTotal, locale),
      sum: formatCurrency(g.linesSum, locale),
    }),
  );
  const unparsed =
    unparsedCount > 0
      ? [t("print.section4.unparsed", { count: unparsedCount }), ...samples.map(asReportText)]
      : [];
  return {
    heading: t("print.section4.heading"),
    note: t("print.section4.note"),
    rows: [...unread, ...groups, ...unparsed],
  };
}

/** A line of the PDF as the report can print it on one line: no control character, at most
 * 90 characters (the width of a report line), cut between characters, never inside one. */
function asReportText(line: string): string {
  const printable = Array.from(line, (char) => {
    const code = char.charCodeAt(0);
    // C0, DEL and C1: what the backend refuses as a control character.
    return code < 32 || (code >= 127 && code <= 159) ? " " : char;
  }).join("");
  return Array.from(printable).slice(0, 90).join("") || "?";
}
