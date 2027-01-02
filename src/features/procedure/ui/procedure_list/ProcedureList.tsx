import { useTranslation } from "react-i18next";
import { SortableHeader } from "@/ui/components";
import type { ProcedureRow } from "../../model";
import { ProcedureListRow } from "./ProcedureListRow";
import type { ProcedureRowHandlers } from "./ProcedureRowActions";
import { useSortProcedureList } from "./useSortProcedureList";

interface ProcedureListProps extends ProcedureRowHandlers {
  rows: ProcedureRow[];
  /** #1242 — the rows that stand out for a moment. */
  highlightedIds?: string[];
  isFiltered?: boolean;
  /** #494 — the unpaid list: what is awaited and from whom, in place of the payment. */
  unpaid?: boolean;
  /** #597 — the written-off list: its own empty text. */
  writtenOff?: boolean;
  /** A read in flight: says so rather than an empty list. */
  isLoading?: boolean;
}

/** The procedures, one line each; the actions and the patient stay when it scrolls sideways. */
export function ProcedureList({
  rows,
  highlightedIds = [],
  isFiltered,
  unpaid,
  writtenOff,
  isLoading,
  ...handlers
}: ProcedureListProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");
  const { sortedRows, sortConfig, handleSort } = useSortProcedureList(rows);

  const sorting = { sort: sortConfig, onSort: handleSort };
  const emptyText = isFiltered
    ? t("filter.empty_search")
    : writtenOff
      ? t("written_off.empty")
      : t("table.empty");

  return (
    <div className="m3-table-container">
      {/* The space under it keeps the last row clear of the messages and of the add button. */}
      <table className="m3-table-dense mb-24 w-full">
        <thead>
          <tr>
            <th className="m3-th m3-td-fixed left-0 w-28">{tc("table.actions")}</th>
            <SortableHeader
              id="procedure-sort-patient-name"
              column="patientName"
              {...sorting}
              className="m3-td-fixed m3-td-fixed-last left-28"
            >
              {t("table.patient")}
            </SortableHeader>
            <th className="m3-th">{t("table.fund")}</th>
            <th className="m3-th">{t("table.procedure_type")}</th>
            <SortableHeader id="procedure-sort-procedure-date" column="procedureDate" {...sorting}>
              {t("table.date")}
            </SortableHeader>
            <SortableHeader
              id="procedure-sort-billed-amount"
              column="billedAmount"
              {...sorting}
              align="end"
            >
              {t("table.amount")}
            </SortableHeader>
            {unpaid ? (
              <>
                <th className="m3-th text-right">{t("table.awaited")}</th>
                <th className="m3-th">{t("table.awaited_from")}</th>
              </>
            ) : (
              <th className="m3-th">{t("table.payment")}</th>
            )}
            <SortableHeader id="procedure-sort-status" column="status" {...sorting}>
              {t("table.status")}
            </SortableHeader>
          </tr>
        </thead>

        <tbody>
          {isLoading || sortedRows.length === 0 ? (
            <tr>
              <td
                id={isLoading ? "procedure-list-loading" : "procedure-list-empty"}
                colSpan={unpaid ? 9 : 8}
                className="m3-td h-20 text-center text-m3-on-surface-variant"
              >
                {isLoading ? t("state.loading") : emptyText}
              </td>
            </tr>
          ) : (
            sortedRows.map((row) => (
              <ProcedureListRow
                key={row.rowId}
                row={row}
                isHighlighted={row.id !== undefined && highlightedIds.includes(row.id)}
                unpaid={unpaid}
                {...handlers}
              />
            ))
          )}
        </tbody>
      </table>
    </div>
  );
}
