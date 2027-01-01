import type { KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { useFormatters } from "@/ui/format/formatters";
import type { ProcedureRow } from "../../model";
import { PAYMENT_METHOD_KEYS } from "../../shared/presenter";
import { ProcedureRowActions, type ProcedureRowHandlers } from "./ProcedureRowActions";
import { StatusBadge } from "./StatusBadge";

interface ProcedureListRowProps extends ProcedureRowHandlers {
  row: ProcedureRow;
  /** #1242 — it stands out for a moment. */
  isHighlighted: boolean;
  /** #494 — what is awaited and from whom, in place of the payment. */
  unpaid?: boolean;
}

/** A procedure of the list, on one line. */
export function ProcedureListRow({
  row,
  isHighlighted,
  unpaid,
  ...handlers
}: ProcedureListRowProps) {
  const { t } = useTranslation("procedure");
  const { formatEuros, formatDate } = useFormatters();

  const method = t(PAYMENT_METHOD_KEYS[row.payment.method]);
  const expected = row.procedure.expected_payment_method;
  const awaitedFromPatient = [
    t("table.awaited_from_patient"),
    ...(expected === "FUND" ? [] : [t(PAYMENT_METHOD_KEYS[expected])]),
  ].join(" · ");

  // PRC-014 — a key pressed on a button of the row is that button's.
  const openOnEnter = (e: KeyboardEvent) => {
    if (e.key !== "Enter" || e.target !== e.currentTarget) return;
    // The window takes the focus at once: the same key would act in it too.
    e.preventDefault();
    handlers.onEdit(row);
  };

  return (
    <tr
      id={`procedure-row-${row.id ?? row.rowId}`}
      className={`${rowClassName(row, isHighlighted)} focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-m3-primary`}
      data-overdue={row.isOverdue || undefined}
      title={row.isOverdue ? t("overdue.row_title") : undefined}
      tabIndex={0}
      onDoubleClick={() => handlers.onEdit(row)}
      onKeyDown={openOnEnter}
    >
      {/* A double-click on an action is not a double-click on the row (PRC-014). */}
      <td className="m3-td m3-td-fixed left-0" onDoubleClick={(e) => e.stopPropagation()}>
        <ProcedureRowActions row={row} {...handlers} />
      </td>
      <td className="m3-td m3-td-fixed m3-td-fixed-last left-20">
        <NameAndCode name={row.patientName} code={row.ssn} />
      </td>
      <td className="m3-td">
        <CodeAndName code={row.fundIdentifier} name={row.fundName} />
      </td>
      <td className="m3-td">
        <span className="block max-w-40 truncate" title={row.procedureName ?? undefined}>
          {row.procedureName ?? "—"}
        </span>
      </td>
      <td className="m3-td">{row.procedureDate ? formatDate(row.procedureDate) : "—"}</td>
      <td className="m3-td text-right">
        {row.billedAmount != null ? formatEuros(row.billedAmount) : "—"}
      </td>
      {unpaid ? (
        <>
          <td className="m3-td text-right font-semibold">{formatEuros(row.awaitedAmount)}</td>
          <td className="m3-td">
            {row.awaitedFrom.kind === "Fund"
              ? t("table.awaited_from_fund", { code: row.fundIdentifier ?? "" })
              : awaitedFromPatient}
          </td>
        </>
      ) : (
        <td className="m3-td">
          {row.payment.date ? `${method} · ${formatDate(row.payment.date)}` : method}
        </td>
      )}
      <td
        className="m3-td"
        title={
          row.fundReconciliationDate
            ? t("table.reconciled_on", { date: formatDate(row.fundReconciliationDate) })
            : undefined
        }
      >
        <div className="flex items-center gap-1">
          <StatusBadge status={row.status} isWrittenOff={row.writtenOffOn != null} />
        </div>
        {row.isOverdue && <span className="sr-only">{t("overdue.row_title")}</span>}
      </td>
    </tr>
  );
}

/** A name, cut when it is long and read whole on hover, then its code in brackets. */
function NameAndCode({ name, code }: { name: string | null; code: string | null }) {
  return (
    <span className="flex w-60 items-baseline gap-2">
      <span className="truncate font-medium text-m3-on-surface" title={name ?? undefined}>
        {name ?? "—"}
      </span>
      {code && <span className="text-xs">({code})</span>}
    </span>
  );
}

/** A code, then its name in brackets, cut when it is long and read whole on hover. */
function CodeAndName({ code, name }: { code: string | null; name: string | null }) {
  return (
    <span className="flex max-w-48 items-baseline gap-2">
      {code ?? "—"}
      {name && (
        <span className="truncate text-xs" title={name}>
          ({name})
        </span>
      )}
    </span>
  );
}

function rowClassName(row: ProcedureRow, isHighlighted: boolean): string {
  if (isHighlighted) return "m3-tr m3-tr-selected";
  return row.isOverdue ? "m3-tr m3-tr-warning" : "m3-tr";
}
