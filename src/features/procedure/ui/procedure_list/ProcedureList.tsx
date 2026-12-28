import { Ban, SquarePen, Trash, Undo2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { IconButton, SortIcon, Tag } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import type { WriteOffAction } from "../../hooks/useProcedureWriteOff";
import type { ProcedureRow } from "../../model";
import { COL_WIDTHS } from "../ui.styles";
import { StatusBadge } from "./StatusBadge";
import { useSortProcedureList } from "./useSortProcedureList";

interface ProcedureListProps {
  rows: ProcedureRow[];
  /** #1242 — the rows that stand out for a moment. */
  highlightedIds?: string[];
  isFiltered?: boolean;
  /** #494 — the unpaid list: what is awaited and from whom, in place of the payment columns. */
  unpaid?: boolean;
  /** #597 — the written-off list: its own empty text. */
  writtenOff?: boolean;
  /** A read in flight: says so rather than an empty list. */
  isLoading?: boolean;
  onEdit: (row: ProcedureRow) => void;
  onDelete: (id: string) => void;
  /** #597 — asks to write the row off (PRO-340) or to undo it (PRO-341). */
  onWriteOff: (row: ProcedureRow, action: WriteOffAction) => void;
}

export function ProcedureList({
  rows,
  highlightedIds = [],
  isFiltered,
  unpaid,
  writtenOff,
  isLoading,
  onEdit,
  onDelete,
  onWriteOff,
}: ProcedureListProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");
  const { formatEuros, formatDate } = useFormatters();
  const { sortedRows, sortConfig, handleSort } = useSortProcedureList(rows);

  return (
    <div className="m3-table-container">
      {/* The space under it keeps the last row clear of the messages and of the add button. */}
      <table className="mb-24 w-full border-collapse min-w-[1100px]">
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
                {isFiltered
                  ? t("filter.empty_search")
                  : writtenOff
                    ? t("written_off.empty")
                    : t("table.empty")}
              </td>
            </tr>
          ) : (
            sortedRows.map((row) => (
              <tr
                key={row.rowId}
                id={`procedure-row-${row.id ?? row.rowId}`}
                className={rowClassName(row, highlightedIds)}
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
                  {row.billedAmount != null ? formatEuros(row.billedAmount) : "—"}
                </td>
                {unpaid ? (
                  <>
                    <td className="m3-td w-28 font-semibold">{formatEuros(row.awaitedAmount)}</td>
                    <td className="m3-td w-28">
                      {row.awaitedFrom.kind === "Fund"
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
                  <div className="flex flex-col items-start gap-1">
                    <StatusBadge status={row.status} />
                    {row.writtenOffOn != null && (
                      <Tag tone="aside" className="whitespace-nowrap">
                        {t("written_off.tag")}
                      </Tag>
                    )}
                  </div>
                  {row.isOverdue && <span className="sr-only">{t("overdue.row_title")}</span>}
                </td>
                {/* PRO-040: a double-click on an action button is not a double-click on the row. */}
                <td className="m3-td text-right" onDoubleClick={(e) => e.stopPropagation()}>
                  <div className="flex gap-1 justify-end">
                    <IconButton
                      id={`procedure-edit-${row.id ?? row.rowId}`}
                      variant="ghost"
                      size="sm"
                      shape="round"
                      aria-label={t("action.edit_title")}
                      icon={<SquarePen size={16} />}
                      onClick={() => onEdit(row)}
                    />
                    {row.writtenOffOn != null ? (
                      <IconButton
                        id={`procedure-undo-write-off-${row.id ?? row.rowId}`}
                        variant="ghost"
                        size="sm"
                        shape="round"
                        aria-label={t("action.undo_write_off.title")}
                        icon={<Undo2 size={16} />}
                        onClick={() => onWriteOff(row, "undo_write_off")}
                      />
                    ) : (
                      <IconButton
                        id={`procedure-write-off-${row.id ?? row.rowId}`}
                        variant="ghost"
                        size="sm"
                        shape="round"
                        aria-label={t("action.write_off.title")}
                        icon={<Ban size={16} />}
                        disabled={!row.id || !row.actions.can_write_off}
                        onClick={() => onWriteOff(row, "write_off")}
                      />
                    )}
                    <IconButton
                      id={`procedure-delete-${row.id ?? row.rowId}`}
                      variant="danger"
                      size="sm"
                      shape="round"
                      aria-label={t("action.delete_title")}
                      icon={<Trash size={16} />}
                      disabled={!row.id || !row.actions.can_delete}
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

function rowClassName(row: ProcedureRow, highlightedIds: string[]): string {
  if (row.id && highlightedIds.includes(row.id)) return "m3-tr m3-tr-selected";
  return row.isOverdue ? "m3-tr m3-tr-warning" : "m3-tr";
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
