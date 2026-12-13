/**
 * BlockedMonthSection - A month the import left as it was: each procedure that blocks it
 * and what to undo on it, in order (EXI-163 to EXI-167).
 */

import { useTranslation } from "react-i18next";
import type { BlockedMonth, ProcedureHold } from "@/bindings";
import { useFormatters } from "@/ui/format/formatters";
import { blockingStatusKey, holdText } from "../../shared/blockedMonthPresenter";

const HEADER = "px-4 py-3 text-left font-semibold text-m3-on-surface";
const CELL = "px-4 py-3 text-left align-top text-m3-on-surface-variant";

export function BlockedMonthSection({ blocked }: { blocked: BlockedMonth }) {
  const { t } = useTranslation("excel-import");
  const { formatCurrency, formatDate, formatMonth } = useFormatters();
  const id = `excel-report-blocked-${blocked.month}`;

  return (
    <section id={id} aria-labelledby={`${id}-title`}>
      <h3 id={`${id}-title`} className="font-semibold text-m3-on-surface mb-1">
        {t("blocked.title", {
          month: formatMonth(blocked.month),
          count: blocked.procedures.length,
        })}
      </h3>
      <p className="text-sm text-m3-on-surface-variant mb-3">{t("blocked.instructions")}</p>
      <div className="overflow-x-auto rounded-xl bg-m3-surface-container">
        <table className="min-w-full text-sm">
          <thead>
            <tr className="bg-m3-surface-container-high">
              <th className={HEADER}>{t("blocked.col_date")}</th>
              <th className={HEADER}>{t("blocked.col_patient")}</th>
              <th className="px-4 py-3 text-right font-semibold text-m3-on-surface">
                {t("blocked.col_amount")}
              </th>
              <th className={HEADER}>{t("blocked.col_status")}</th>
              <th className={HEADER}>{t("blocked.col_undo")}</th>
            </tr>
          </thead>
          <tbody>
            {blocked.procedures.map((procedure) => (
              <tr key={procedure.procedure_id}>
                <td className={`${CELL} tabular-nums whitespace-nowrap`}>
                  {formatDate(procedure.procedure_date)}
                </td>
                <td className="px-4 py-3 text-left align-top font-medium text-m3-on-surface whitespace-nowrap">
                  {procedure.patient_name ?? "—"}
                </td>
                <td className="px-4 py-3 text-right align-top text-m3-on-surface-variant tabular-nums whitespace-nowrap">
                  {formatCurrency(procedure.billed_amount)}
                </td>
                <td className={`${CELL} whitespace-nowrap`}>
                  {t(blockingStatusKey(procedure.payment_status))}
                </td>
                <td className={CELL}>
                  <Holds holds={procedure.holds} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

/** What holds one procedure, the first to undo on top. */
function Holds({ holds }: { holds: ProcedureHold[] }) {
  const { t } = useTranslation("excel-import");
  const { formatCurrency, formatDate } = useFormatters();

  if (holds.length === 0) return "—";
  return (
    <ol className="space-y-2">
      {holds.map((hold, index) => {
        const { key, params, pageKey, otherMonthProcedures } = holdText(
          hold,
          formatDate,
          formatCurrency,
        );
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: a fixed list, where two refunds may read the same
          <li key={index}>
            <p className="text-m3-on-surface">{t(key, params)}</p>
            <p className="text-xs">{t("blocked.page", { page: t(pageKey) })}</p>
            {otherMonthProcedures > 0 && (
              <p className="text-xs text-m3-error font-medium">
                {t("blocked.other_months", { count: otherMonthProcedures })}
              </p>
            )}
          </li>
        );
      })}
    </ol>
  );
}
