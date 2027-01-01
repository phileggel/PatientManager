import { ChevronLeft, ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { CompactSelectField, IconButton, SearchField, Switch } from "@/ui/components";
import { WRITTEN_OFF } from "../hooks/useShownProcedures";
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
  /** The month an arrow shows (PRC-017), `null` past the years offered. */
  previousMonth: MonthOfYear | null;
  nextMonth: MonthOfYear | null;
  onMonthShown: (month: MonthOfYear) => void;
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
}

const STATUS_CHOICES = [
  ["", "filter.all_statuses"],
  ["NONE", "status.none"],
  ["CREATED", "status.created"],
  ["RECONCILED", "status.reconciled"],
  ["PARTIALLY_RECONCILED", "status.partially_reconciled"],
  ["DIRECTLY_PAID", "status.directly_paid"],
  ["FUND_PAID", "status.fund_paid"],
  ["PARTIALLY_FUND_PAID", "status.partially_fund_paid"],
  ["IMPORT_DIRECTLY_PAID", "status.import_directly_paid"],
  ["IMPORT_FUND_PAID", "status.import_fund_paid"],
  ["OVERPAID", "status.overpaid"],
  ["OVERPAYMENT_REFUND", "status.overpayment_refund"],
  [WRITTEN_OFF, "filter.written_off"],
] as const;

/**
 * The procedures page's header (PRO-010, PRO-060, PRO-100): the period, the
 * filters, the search and the totals follow each other, and wrap where the
 * window is too narrow for one line (#752).
 */
export function ProcedurePageHeader({
  selectedMonth,
  selectedYear,
  yearRange,
  onMonthChange,
  onYearChange,
  previousMonth,
  nextMonth,
  onMonthShown,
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
}: ProcedurePageHeaderProps) {
  const { t } = useTranslation("procedure");

  const arrow = (to: "previous" | "next", target: MonthOfYear | null, icon: ReactNode) => (
    <IconButton
      id={`procedure-${to}-month`}
      size="sm"
      shape="round"
      aria-label={t(`period.${to}`)}
      icon={icon}
      disabled={target === null}
      onClick={() => target && onMonthShown(target)}
    />
  );

  return (
    <div
      id="procedure-page-header"
      className="bg-m3-surface-container-low px-4 py-2 shrink-0 flex flex-wrap items-center gap-x-5 gap-y-2"
    >
      {writtenOffOnly ? null : unpaidOnly ? (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-2">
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
        <div className="flex items-center gap-1">
          {arrow("previous", previousMonth, <ChevronLeft size={18} />)}
          <PeriodSelector
            selectedMonth={selectedMonth}
            selectedYear={selectedYear}
            yearRange={yearRange}
            onMonthChange={onMonthChange}
            onYearChange={onYearChange}
          />
          {arrow("next", nextMonth, <ChevronRight size={18} />)}
        </div>
      )}
      <CompactSelectField
        id="status-filter"
        aria-label={t("table.status")}
        className="w-37"
        title={t(STATUS_CHOICES.find(([value]) => value === selectedStatus)?.[1] ?? "")}
        value={selectedStatus}
        onChange={(e) => onStatusChange(e.target.value)}
      >
        {STATUS_CHOICES.map(([value, label]) => (
          <option key={value} value={value}>
            {t(label)}
          </option>
        ))}
      </CompactSelectField>
      <Switch
        id="procedure-unpaid-switch"
        checked={unpaidOnly}
        onChange={onUnpaidOnlyChange}
        label={t("filter.unpaid_only")}
      />
      <label htmlFor="procedure-search" className="sr-only">
        {t("filter.placeholder")}
      </label>
      <div className="grow basis-48 max-w-80 [&_input]:py-2">
        <SearchField
          id="procedure-search"
          value={searchTerm}
          onChange={onSearchChange}
          placeholder={t("filter.placeholder")}
        />
      </div>
      <SummaryStats rows={rows} />
    </div>
  );
}
