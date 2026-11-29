import { Edit, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { IconButton, SortIcon } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { isBlockingStatus, type ProcedureRow } from "../../model";
import { COL_WIDTHS } from "../ui.styles";
import { StatusBadge } from "./StatusBadge";
import { useSortProcedureList } from "./useSortProcedureList";

interface ProcedureListProps {
  rows: ProcedureRow[];
  isFiltered?: boolean;
  /** #494 — the unpaid list: what is awaited and from whom, in place of the payment columns. */
  unpaid?: boolean;
  /** A read in flight: says so rather than an empty list. */
  isLoading?: boolean;
  onEdit: (row: ProcedureRow) => void;
  onDelete: (id: string) => void;
}

export function ProcedureList({
  rows,
  isFiltered,
  unpaid,
  isLoading,
  onEdit,
  onDelete,
}: ProcedureListProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");
  const { formatCurrency, formatDate } = useFormatters();
  const { sortedRows, sortConfig, handleSort } = useSortProcedureList(rows);

  return (
    <div className="m3-table-container">
      <table className="w-full border-collapse min-w-[1100px]">
        <thead>
          <tr>
            <th
              className={`m3-th ${COL_WIDTHS.patientName}`}
              onClick={() => handleSort("patientName")}
            >
              <div className="flex items-center gap-1">
                {t("table.patient")}
                <SortIcon
                  active={sortConfig.key === "patientName"}
                  direction={sortConfig.direction}
                />
              </div>
            </th>
            <th className={`m3-th ${COL_WIDTHS.ssn}`}>{t("table.ssn")}</th>
            <th className={`m3-th ${COL_WIDTHS.fundId}`}>{t("table.fund_code")}</th>
            <th className={`m3-th ${COL_WIDTHS.fundName}`}>{t("table.fund_name")}</th>
            <th className={`m3-th ${COL_WIDTHS.procedureType}`}>{t("table.procedure_type")}</th>
            <th className={`m3-th ${COL_WIDTHS.date}`} onClick={() => handleSort("procedureDate")}>
              <div className="flex items-center gap-1">
                {t("table.date")}
                <SortIcon
                  active={sortConfig.key === "procedureDate"}
                  direction={sortConfig.direction}
                />
              </div>
            </th>
            <th className={`m3-th ${COL_WIDTHS.amount}`} onClick={() => handleSort("billedAmount")}>
              <div className="flex items-center gap-1">
                {t("table.amount")}
                <SortIcon
                  active={sortConfig.key === "billedAmount"}
                  direction={sortConfig.direction}
                />
              </div>
            </th>
            {unpaid ? (
              <>
                <th className="m3-th w-28">{t("table.awaited")}</th>
                <th className="m3-th w-28">{t("table.awaited_from")}</th>
              </>
            ) : (
              <>
                <th className="m3-th w-24">{t("table.payment_method")}</th>
                <th className="m3-th w-28">{t("table.reconciled_date")}</th>
                <th className="m3-th w-28">{t("table.confirmed_date")}</th>
              </>
            )}
            <th className="m3-th w-28" onClick={() => handleSort("status")}>
              <div className="flex items-center gap-1">
                {t("table.status")}
                <SortIcon active={sortConfig.key === "status"} direction={sortConfig.direction} />
              </div>
            </th>
            <th className="m3-th">{tc("table.actions")}</th>
          </tr>
        </thead>

        <tbody>
          {isLoading ? (
            <tr>
              <td colSpan={12} className="m3-td text-center py-8 text-m3-on-surface-variant">
                {t("state.loading")}
              </td>
            </tr>
          ) : sortedRows.length === 0 ? (
            <tr>
              <td colSpan={12} className="m3-td text-center py-8">
                {isFiltered ? t("filter.empty_search") : t("table.empty")}
              </td>
            </tr>
          ) : (
            sortedRows.map((row) => (
              <tr
                key={row.rowId}
                id={`procedure-row-${row.id ?? row.rowId}`}
                className={row.isOverdue ? "m3-tr m3-tr-warning" : "m3-tr"}
                data-overdue={row.isOverdue || undefined}
                title={row.isOverdue ? t("overdue.row_title") : undefined}
                onDoubleClick={() => onEdit(row)}
              >
                <td className={`m3-td ${COL_WIDTHS.patientName}`}>{row.patientName ?? "—"}</td>
                <td className={`m3-td ${COL_WIDTHS.ssn}`}>{row.ssn ?? "—"}</td>
                <td className={`m3-td ${COL_WIDTHS.fundId}`}>{row.fundIdentifier ?? "—"}</td>
                <td className={`m3-td ${COL_WIDTHS.fundName}`}>{row.fundName ?? "—"}</td>
                <td className={`m3-td ${COL_WIDTHS.procedureType}`}>{row.procedureName ?? "—"}</td>
                <td className={`m3-td ${COL_WIDTHS.date}`}>
                  {row.procedureDate ? formatDate(row.procedureDate) : "—"}
                </td>
                <td className={`m3-td ${COL_WIDTHS.amount}`}>
                  {row.billedAmount != null
                    ? formatCurrency(Math.round(row.billedAmount * 1000))
                    : "—"}
                </td>
                {unpaid ? (
                  <>
                    <td className="m3-td w-28 font-semibold">
                      {row.awaitedAmount != null
                        ? formatCurrency(Math.round(row.awaitedAmount * 1000))
                        : "—"}
                    </td>
                    <td className="m3-td w-28">
                      {row.awaitedFrom?.kind === "Fund"
                        ? t("table.awaited_from_fund", { code: row.fundIdentifier ?? "" })
                        : t("table.awaited_from_patient")}
                    </td>
                  </>
                ) : (
                  <>
                    <td className="m3-td w-24">
                      {row.paymentMethod ? formatPaymentMethod(row.paymentMethod, t) : "—"}
                    </td>
                    <td className="m3-td w-28">
                      {row.fundReconciliationDate ? formatDate(row.fundReconciliationDate) : "—"}
                    </td>
                    <td className="m3-td w-28">
                      {row.confirmedPaymentDate ? formatDate(row.confirmedPaymentDate) : "—"}
                    </td>
                  </>
                )}
                <td className="m3-td w-28">
                  <StatusBadge status={row.status} />
                  {row.isOverdue && <span className="sr-only">{t("overdue.row_title")}</span>}
                </td>
                {/* PRO-040: a double-click on an action button is not a double-click on the row. */}
                <td className="m3-td text-right" onDoubleClick={(e) => e.stopPropagation()}>
                  <div className="flex gap-1 justify-end">
                    <IconButton
                      variant="ghost"
                      size="sm"
                      shape="round"
                      aria-label={t("action.edit_title")}
                      icon={<Edit size={16} />}
                      onClick={() => onEdit(row)}
                    />
                    <IconButton
                      variant="danger"
                      size="sm"
                      shape="round"
                      aria-label={t("action.delete_title")}
                      icon={<Trash2 size={16} />}
                      disabled={!row.id || isBlockingStatus(row.status)}
                      onClick={() => row.id && onDelete(row.id)}
                    />
                  </div>
                </td>
              </tr>
            ))
          )}
        </tbody>
      </table>
    </div>
  );
}

function formatPaymentMethod(method: string, t: (key: string) => string): string {
  const map: Record<string, string> = {
    NONE: t("form.payment.none"),
    CASH: t("form.payment.cash"),
    CHECK: t("form.payment.check"),
    BANK_CARD: t("form.payment.card"),
    BANK_TRANSFER: t("form.payment.transfer"),
  };
  return map[method] ?? method;
}
