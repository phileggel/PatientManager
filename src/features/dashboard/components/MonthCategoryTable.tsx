import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { MonthlyTable } from "@/bindings";
import { useFormatters } from "@/ui/format/formatters";
import type { CategoryColumn } from "../shared/presenter";

interface MonthCategoryTableProps {
  title: string;
  /** None for a year with no procedure and no payment: every month shows empty. */
  table: MonthlyTable | undefined;
  columns: CategoryColumn[];
  annualProcedureCount: number;
}

export function MonthCategoryTable({
  title,
  table,
  columns,
  annualProcedureCount,
}: MonthCategoryTableProps) {
  const { t, i18n } = useTranslation("dashboard");
  const { formatCurrency } = useFormatters();

  const months = useMemo(
    () =>
      Array.from({ length: 12 }, (_, i) =>
        new Intl.DateTimeFormat(i18n.language, { month: "short" }).format(new Date(2024, i, 1)),
      ),
    [i18n.language],
  );

  const amountOf = (month: number, index: number) => table?.months[month]?.amounts[index] ?? 0;
  const rowTotals = months.map((_, month) =>
    columns.reduce((sum, { index }) => sum + amountOf(month, index), 0),
  );
  const colTotals = columns.map(({ index }) =>
    months.reduce((sum, _, month) => sum + amountOf(month, index), 0),
  );

  const grandTotal = rowTotals.reduce((sum, val) => sum + val, 0);

  return (
    <div className="rounded-xl bg-m3-surface-container-lowest overflow-hidden shadow-elevation-1">
      <div className="px-3 py-2 bg-m3-surface-container-low">
        <h3 className="text-xs font-semibold text-m3-primary">{title}</h3>
      </div>

      <div className="overflow-x-auto">
        <table aria-label={title} className="min-w-full text-xs">
          <thead className="bg-m3-surface-container-low">
            <tr>
              <th className="px-2 py-1 text-left text-xs font-medium text-m3-on-surface-variant">
                {t("table.month")}
              </th>
              <th className="px-2 py-1 text-right text-xs font-medium text-m3-on-surface-variant whitespace-nowrap">
                {t("table.patients")}
              </th>
              <th className="px-2 py-1 text-right text-xs font-medium text-m3-on-surface-variant whitespace-nowrap">
                {t("table.procedures")}
              </th>
              {columns.map(({ index, label }) => (
                <th
                  key={index}
                  className="px-2 py-1 text-right text-xs font-medium text-m3-on-surface-variant whitespace-nowrap"
                >
                  {label}
                </th>
              ))}
              <th className="px-2 py-1 text-right text-xs font-semibold text-m3-on-surface">
                {t("table.total")}
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-m3-outline-variant/10">
            {months.map((month, idx) => {
              const monthData = table?.months[idx];

              return (
                <tr key={month} className="hover:bg-m3-surface-container">
                  <td className="px-2 py-1 font-medium text-m3-on-surface text-xs">{month}</td>
                  <td className="px-2 py-1 text-right text-m3-on-surface-variant whitespace-nowrap text-xs">
                    {monthData?.patient_count ?? 0}
                  </td>
                  <td className="px-2 py-1 text-right text-m3-on-surface-variant whitespace-nowrap text-xs">
                    {monthData?.procedure_count ?? 0}
                  </td>
                  {columns.map(({ index }) => {
                    const value = amountOf(idx, index);
                    return (
                      <td
                        key={index}
                        className="px-2 py-1 text-right text-m3-on-surface-variant whitespace-nowrap text-xs"
                      >
                        {value > 0 ? formatCurrency(value) : "—"}
                      </td>
                    );
                  })}
                  <td className="px-2 py-1 text-right font-semibold text-m3-on-surface whitespace-nowrap text-xs">
                    {(rowTotals[idx] ?? 0) > 0 ? formatCurrency(rowTotals[idx] ?? 0) : "—"}
                  </td>
                </tr>
              );
            })}
          </tbody>
          <tfoot className="bg-m3-surface-container-low">
            <tr>
              <td className="px-2 py-1 font-semibold text-m3-on-surface text-xs">
                {t("table.total")}
              </td>
              <td className="px-2 py-1 text-right font-semibold text-m3-on-surface whitespace-nowrap text-xs">
                {table?.patient_count ?? 0}
              </td>
              <td className="px-2 py-1 text-right font-semibold text-m3-on-surface whitespace-nowrap text-xs">
                {annualProcedureCount}
              </td>
              {columns.map(({ index }, idx) => (
                <td
                  key={index}
                  className="px-2 py-1 text-right font-semibold text-m3-on-surface whitespace-nowrap text-xs"
                >
                  {(colTotals[idx] ?? 0) > 0 ? formatCurrency(colTotals[idx] ?? 0) : "—"}
                </td>
              ))}
              <td className="px-2 py-1 text-right font-bold text-m3-primary whitespace-nowrap text-xs">
                {formatCurrency(grandTotal)}
              </td>
            </tr>
          </tfoot>
        </table>
      </div>
    </div>
  );
}
