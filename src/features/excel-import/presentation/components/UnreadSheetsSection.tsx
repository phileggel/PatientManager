/**
 * UnreadSheetsSection - The months of which the import read no row, each with what to
 * correct in the workbook (EXI-015, EXI-016, EXI-220).
 */

import { useTranslation } from "react-i18next";
import type { UnreadSheet } from "@/bindings";
import { formatUnreadSheet } from "../../shared/unreadSheetPresenter";

const HEADER = "px-4 py-3 text-left font-semibold text-m3-on-surface";

export function UnreadSheetsSection({ sheets }: { sheets: UnreadSheet[] }) {
  const { t } = useTranslation("excel-import");
  const id = "excel-report-unread-sheets";

  return (
    <section id={id} aria-labelledby={`${id}-title`}>
      <h3 id={`${id}-title`} className="font-semibold text-m3-on-surface mb-1">
        {t("parsing_report.unread_sheets_title", { count: sheets.length })}
      </h3>
      <p className="text-sm text-m3-on-surface-variant mb-3">
        {t("parsing_report.unread_sheets_instructions")}
      </p>
      <div className="overflow-x-auto rounded-xl bg-m3-surface-container">
        <table className="min-w-full text-sm">
          <thead>
            <tr className="bg-m3-surface-container-high">
              <th className={HEADER}>{t("parsing_report.col_month")}</th>
              <th className={HEADER}>{t("parsing_report.col_reason")}</th>
            </tr>
          </thead>
          <tbody>
            {sheets.map(({ month, reason }) => {
              const { key, params } = formatUnreadSheet(reason);
              return (
                <tr key={month}>
                  <td className="px-4 py-3 text-left align-top font-medium text-m3-on-surface whitespace-nowrap">
                    {t(`sheet_selection.sheets.${month}`)}
                  </td>
                  <td className="w-full px-4 py-3 text-left align-top text-m3-on-surface-variant">
                    {t(key, params)}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}
