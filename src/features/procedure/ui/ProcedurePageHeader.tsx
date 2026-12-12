import { useTranslation } from "react-i18next";
import { CompactSelectField, SearchField, Switch } from "@/ui/components";
import type { MonthOfYear } from "../hooks/useUnpaidProcedures";
import type { ProcedureRow } from "../model/procedure-row.types";
import { PeriodSelector } from "./PeriodSelector";
import { SummaryStats } from "./SummaryStats";

interface ProcedurePageHeaderProps {
  selectedMonth: number;
  selectedYear: number;
  yearRange: { min: number; max: number };
  onMonthChange: (month: number) => void;
  onYearChange: (year: number) => void;
  selectedStatus: string;
  onStatusChange: (status: string) => void;
  searchTerm: string;
  onSearchChange: (term: string) => void;
  rows: ProcedureRow[];
  /** #494 — the unpaid list: a period from one month to another instead of the month. */
  unpaidOnly: boolean;
  onUnpaidOnlyChange: (on: boolean) => void;
  unpaidPeriod: { from: MonthOfYear; to: MonthOfYear };
  onUnpaidPeriodChange: (period: { from: MonthOfYear; to: MonthOfYear }) => void;
  /** #597 — the written-off list, whatever the month (PRO-344): no period then. */
  writtenOffOnly: boolean;
  onWrittenOffOnlyChange: (on: boolean) => void;
}

/**
 * The procedures page's header (PRO-010, PRO-060, PRO-100): the period, the
 * status filter and the search on a first line, the totals on a second; each
 * line wraps in a narrow window (#752).
 */
export function ProcedurePageHeader({
  selectedMonth,
  selectedYear,
  yearRange,
  onMonthChange,
  onYearChange,
  selectedStatus,
  onStatusChange,
  searchTerm,
  onSearchChange,
  rows,
  unpaidOnly,
  onUnpaidOnlyChange,
  unpaidPeriod,
  onUnpaidPeriodChange,
  writtenOffOnly,
  onWrittenOffOnlyChange,
}: ProcedurePageHeaderProps) {
  const { t } = useTranslation("procedure");

  return (
    <div
      id="procedure-page-header"
      className="bg-m3-surface-container-low p-4 shrink-0 flex flex-col gap-3"
    >
      <div className="flex flex-wrap items-center gap-x-6 gap-y-3">
        <Switch
          id="procedure-unpaid-switch"
          checked={unpaidOnly}
          onChange={onUnpaidOnlyChange}
          label={t("filter.unpaid_only")}
        />
        <Switch
          id="procedure-written-off-switch"
          checked={writtenOffOnly}
          onChange={onWrittenOffOnlyChange}
          label={t("filter.written_off_only")}
        />
        {writtenOffOnly ? null : unpaidOnly ? (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
            <span id="unpaid-from-label" className="text-sm font-medium text-m3-primary">
              {t("period.from")}
            </span>
            <fieldset aria-labelledby="unpaid-from-label" className="m-0 min-w-0 border-0 p-0">
              <PeriodSelector
                idPrefix="unpaid-from-"
                selectedMonth={unpaidPeriod.from.month}
                selectedYear={unpaidPeriod.from.year}
                yearRange={yearRange}
                onMonthChange={(month) =>
                  onUnpaidPeriodChange({ ...unpaidPeriod, from: { ...unpaidPeriod.from, month } })
                }
                onYearChange={(year) =>
                  onUnpaidPeriodChange({ ...unpaidPeriod, from: { ...unpaidPeriod.from, year } })
                }
              />
            </fieldset>
            <span id="unpaid-to-label" className="text-sm font-medium text-m3-primary">
              {t("period.to")}
            </span>
            <fieldset aria-labelledby="unpaid-to-label" className="m-0 min-w-0 border-0 p-0">
              <PeriodSelector
                idPrefix="unpaid-to-"
                selectedMonth={unpaidPeriod.to.month}
                selectedYear={unpaidPeriod.to.year}
                yearRange={yearRange}
                onMonthChange={(month) =>
                  onUnpaidPeriodChange({ ...unpaidPeriod, to: { ...unpaidPeriod.to, month } })
                }
                onYearChange={(year) =>
                  onUnpaidPeriodChange({ ...unpaidPeriod, to: { ...unpaidPeriod.to, year } })
                }
              />
            </fieldset>
          </div>
        ) : (
          <PeriodSelector
            selectedMonth={selectedMonth}
            selectedYear={selectedYear}
            yearRange={yearRange}
            onMonthChange={onMonthChange}
            onYearChange={onYearChange}
          />
        )}
        <div className="flex grow basis-88 items-center gap-4">
          <CompactSelectField
            id="status-filter"
            value={selectedStatus}
            onChange={(e) => onStatusChange(e.target.value)}
          >
            <option value="">{t("filter.all_statuses")}</option>
            <option value="NONE">{t("status.none")}</option>
            <option value="CREATED">{t("status.created")}</option>
            <option value="RECONCILED">{t("status.reconciled")}</option>
            <option value="PARTIALLY_RECONCILED">{t("status.partially_reconciled")}</option>
            <option value="DIRECTLY_PAID">{t("status.directly_paid")}</option>
            <option value="FUND_PAID">{t("status.fund_paid")}</option>
            <option value="PARTIALLY_FUND_PAID">{t("status.partially_fund_paid")}</option>
            <option value="IMPORT_DIRECTLY_PAID">{t("status.import_directly_paid")}</option>
            <option value="IMPORT_FUND_PAID">{t("status.import_fund_paid")}</option>
            <option value="OVERPAID">{t("status.overpaid")}</option>
            <option value="OVERPAYMENT_REFUND">{t("status.overpayment_refund")}</option>
          </CompactSelectField>
          <label htmlFor="procedure-search" className="sr-only">
            {t("filter.placeholder")}
          </label>
          <div className="flex-1 min-w-36 max-w-md">
            <SearchField
              id="procedure-search"
              value={searchTerm}
              onChange={onSearchChange}
              placeholder={t("filter.placeholder")}
            />
          </div>
        </div>
      </div>
      <SummaryStats rows={rows} />
    </div>
  );
}
