import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { ImportExecutionResult } from "@/bindings";
import { logger } from "@/infra/logger";
import { Button, Dialog } from "@/ui/components";
import { formatSkipReason } from "../../shared/skipReasonPresenter";
import { BlockedMonthSection } from "./BlockedMonthSection";
import { UnreadSheetsSection } from "./UnreadSheetsSection";

interface ParsingReportModalProps {
  isOpen: boolean;
  onClose: () => void;
  /** EXI-220 — the import's four lists, merged and sorted by the backend. */
  report: Pick<
    ImportExecutionResult,
    "blocked_months" | "missing_sheets" | "unread_sheets" | "skipped_rows"
  >;
}

export function ParsingReportModal({ isOpen, onClose, report }: ParsingReportModalProps) {
  const { t } = useTranslation("excel-import");

  useEffect(() => {
    logger.info("[ParsingReportModal] Component mounted");
  }, []);

  const {
    blocked_months: blockedMonths,
    missing_sheets: missingSheets,
    unread_sheets: unreadSheets,
    skipped_rows: skippedRows,
  } = report;
  const hasSkippedRows = skippedRows.length > 0;
  const hasMissingSheets = missingSheets.length > 0;
  const hasUnreadSheets = unreadSheets.length > 0;
  const hasAnyIssue =
    hasSkippedRows || hasMissingSheets || hasUnreadSheets || blockedMonths.length > 0;

  return (
    <Dialog
      id="excel-parsing-report-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={t("parsing_report.unified_title")}
      maxWidth="max-w-4xl"
      actions={
        <Button id="excel-parsing-report-close" variant="primary" onClick={onClose}>
          {t("parsing_report.close")}
        </Button>
      }
    >
      <div className="space-y-6 pb-2">
        {/* Summary */}
        <div className="bg-m3-surface-container rounded-xl p-4">
          <h3 className="font-semibold text-m3-on-surface mb-2">{t("parsing_report.summary")}</h3>
          <div className="space-y-1 text-sm text-m3-on-surface-variant">
            <p>
              <span className="font-medium">{t("parsing_report.blocked_months")}</span>{" "}
              {blockedMonths.length}
            </p>
            <p>
              <span className="font-medium">{t("parsing_report.unread_sheets")}</span>{" "}
              {unreadSheets.length}
            </p>
            <p>
              <span className="font-medium">{t("parsing_report.skipped_rows")}</span>{" "}
              {skippedRows.length}
            </p>
            <p>
              <span className="font-medium">{t("parsing_report.missing_sheets")}</span>{" "}
              {missingSheets.length}
            </p>
          </div>
        </div>

        {blockedMonths.map((blocked) => (
          <BlockedMonthSection key={blocked.month} blocked={blocked} />
        ))}

        {hasUnreadSheets && <UnreadSheetsSection sheets={unreadSheets} />}

        {/* Missing Sheets */}
        {hasMissingSheets && (
          <div>
            <h3 className="font-semibold text-m3-on-surface mb-3">
              {t("parsing_report.missing_sheets_title")}
            </h3>
            <div className="bg-m3-surface-container rounded-xl p-4">
              <p className="text-sm text-m3-on-surface-variant mb-4">
                {t("parsing_report.missing_sheets_desc", {
                  count: missingSheets.length,
                })}
              </p>
              <div className="grid grid-cols-2 gap-3">
                {missingSheets.map((sheet) => (
                  <div
                    key={sheet}
                    className="bg-m3-primary/10 rounded-xl px-3 py-2 text-m3-primary font-semibold text-sm"
                  >
                    {t(`sheet_selection.sheets.${sheet}`, { defaultValue: sheet })}
                  </div>
                ))}
              </div>
            </div>
          </div>
        )}

        {/* Skipped Rows — single flat table, sheet column inline */}
        {hasSkippedRows && (
          <div>
            <h3 className="font-semibold text-m3-on-surface mb-3">
              {t("parsing_report.skipped_rows_title", { count: skippedRows.length })}
            </h3>
            <div className="overflow-x-auto rounded-xl bg-m3-surface-container">
              <table className="min-w-full text-sm">
                <thead>
                  <tr className="bg-m3-surface-container-high">
                    <th className="px-4 py-3 text-left font-semibold text-m3-on-surface">
                      {t("parsing_report.col_sheet")}
                    </th>
                    <th className="px-4 py-3 text-center font-semibold text-m3-on-surface">
                      {t("parsing_report.col_row")}
                    </th>
                    <th className="px-4 py-3 text-left font-semibold text-m3-on-surface">
                      {t("parsing_report.col_patient")}
                    </th>
                    <th className="px-4 py-3 text-left font-semibold text-m3-on-surface">
                      {t("parsing_report.col_reason")}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {skippedRows.map(({ sheet, row_number, patient_name, reason }) => {
                    const { key, params } = formatSkipReason(reason);
                    const reasonText = t(key, params);
                    return (
                      <tr
                        // The header row has one line for each column not read (EXI-018).
                        key={`${sheet}-${row_number}-${reasonText}`}
                        className="hover:bg-m3-surface-variant/20 transition-colors"
                      >
                        <td className="px-4 py-3 text-left font-medium text-m3-on-surface">
                          {sheet}
                        </td>
                        <td className="px-4 py-3 text-center text-m3-on-surface-variant">
                          {row_number}
                        </td>
                        <td className="px-4 py-3 text-left text-m3-on-surface">
                          {patient_name ?? "—"}
                        </td>
                        <td className="px-4 py-3 text-left text-m3-on-surface-variant">
                          {reasonText}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {/* No Issues */}
        {!hasAnyIssue && (
          <div className="bg-m3-tertiary-container/30 rounded-xl p-4">
            <p className="text-sm text-m3-on-tertiary-container font-medium">
              ✓ {t("parsing_report.no_issues")}
            </p>
          </div>
        )}
      </div>
    </Dialog>
  );
}
