import { useTranslation } from "react-i18next";
import type { DirectPaymentProcedureCandidate } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { Button, Checkbox, ErrorNotice } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { READ_METHOD_KEYS } from "../shared/presenter";
import type { AwaitedState } from "./useAwaitedList";

interface AwaitedListProps {
  awaited: AwaitedState;
  onRecord: () => void;
}

const COLUMN_COUNT = 6;

/** What waits for a direct payment, to tick, and the bar that records its payment (BSM-074). */
export function AwaitedList({ awaited, onRecord }: AwaitedListProps) {
  const { t } = useTranslation("bank");
  const { formatCurrency, formatDate } = useFormatters();
  const funds = useCacheStore((state) => state.funds);
  const procedureTypes = useCacheStore((state) => state.procedureTypes);
  const { kept, list, fromFund, tickedIds, method, patientOf, totalAmountMillis } = awaited;
  const query = awaited.searchTerm.trim();
  const count = tickedIds.length;

  const methodOf = (procedure: DirectPaymentProcedureCandidate) => {
    const label = t(READ_METHOD_KEYS[procedure.payment_method]);
    if (procedure.payment_method !== "FUND") return label;
    const fund = funds.find((f) => f.id === procedure.fund_id);
    return fund ? `${label} ${fund.fund_identifier}` : label;
  };

  const renderRow = (procedure: DirectPaymentProcedureCandidate) => {
    const id = procedure.procedure_id;
    const isTicked = tickedIds.includes(id);
    // DPY-031 — one method at a time, and those of a fund with any.
    const isOff =
      method !== null && procedure.payment_method !== "FUND" && procedure.payment_method !== method;
    const patient = patientOf.get(procedure.patient_id);
    const checkId = `direct-payment-awaited-check-${id}`;
    return (
      <tr
        key={id}
        id={`direct-payment-awaited-row-${id}`}
        className={`m3-tr ${isTicked ? "m3-tr-selected" : ""} ${isOff ? "opacity-45" : ""}`}
      >
        <td className="m3-td w-10">
          <Checkbox
            id={checkId}
            labelledBy={`${checkId}-patient ${checkId}-type ${checkId}-date`}
            checked={isTicked}
            disabled={isOff}
            onChange={() => awaited.toggle(id)}
          />
        </td>
        <td className="m3-td">
          <label id={`${checkId}-patient`} htmlFor={checkId}>
            <span className="font-medium text-m3-on-surface">{patient?.name ?? "—"}</span>{" "}
            {patient?.ssn && <span className="text-xs">({patient.ssn})</span>}
          </label>
        </td>
        <td id={`${checkId}-type`} className="m3-td">
          {procedureTypes.find((type) => type.id === procedure.procedure_type_id)?.name ?? "—"}
        </td>
        <td id={`${checkId}-date`} className="m3-td">
          {formatDate(procedure.procedure_date)}
        </td>
        <td className="m3-td">{methodOf(procedure)}</td>
        <td className="m3-td text-right font-semibold text-m3-on-surface">
          {formatCurrency(procedure.billed_amount)}
        </td>
      </tr>
    );
  };

  const isNothingShown = kept.length + list.length + fromFund.length === 0;

  return (
    <>
      <div id="direct-payment-awaited" className="m3-table-container flex-1">
        <table className="w-full border-collapse">
          <thead className="sticky top-0 bg-m3-surface-container z-10">
            <tr>
              <th className="m3-th w-10" aria-label={t("transfer.direct.awaited.columns.tick")} />
              <th className="m3-th">{t("transfer.direct.awaited.columns.patient")}</th>
              <th className="m3-th">{t("transfer.direct.awaited.columns.procedure")}</th>
              <th className="m3-th">{t("transfer.direct.awaited.columns.date")}</th>
              <th className="m3-th">{t("transfer.direct.awaited.columns.payment")}</th>
              <th className="m3-th text-right">{t("transfer.direct.awaited.columns.amount")}</th>
            </tr>
          </thead>
          <tbody>
            {[...kept, ...list].map(renderRow)}
            {fromFund.length > 0 && (
              <tr id="direct-payment-awaited-from-fund">
                <td colSpan={COLUMN_COUNT} className="m3-td pt-4 font-medium text-m3-on-surface">
                  {t("transfer.direct.awaited.from_fund")}
                </td>
              </tr>
            )}
            {fromFund.map(renderRow)}
            {isNothingShown && (
              <tr id="direct-payment-awaited-none">
                <td
                  colSpan={COLUMN_COUNT}
                  className="m3-td text-center py-12 text-m3-on-surface-variant"
                >
                  {awaited.isLoading ? (
                    t("transfer.select_procedures.loading")
                  ) : awaited.loadFailed ? (
                    <ErrorNotice id="direct-payment-awaited-load-error" variant="text">
                      {t("transfer.select_procedures.load_error")}
                    </ErrorNotice>
                  ) : query ? (
                    t("transfer.select_procedures.no_match", { query })
                  ) : (
                    t("transfer.direct.awaited.empty")
                  )}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
      {awaited.isAnyPayable && (
        <div
          id="direct-payment-awaited-bar"
          className="flex items-center justify-between gap-4 px-6 py-3 bg-m3-surface-container-high"
        >
          <p role="status" className="text-sm text-m3-on-surface-variant">
            {count === 0
              ? t("transfer.direct.awaited.hint")
              : t("transfer.direct.awaited.ticked", { count })}
          </p>
          <Button
            id="direct-payment-awaited-record"
            variant="primary"
            disabled={count === 0}
            onClick={onRecord}
          >
            {count === 0 || totalAmountMillis === null
              ? t("transfer.direct.save")
              : t("transfer.direct.save_amount", { amount: formatCurrency(totalAmountMillis) })}
          </Button>
        </div>
      )}
    </>
  );
}
