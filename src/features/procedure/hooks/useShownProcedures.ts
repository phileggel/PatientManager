import { useCallback, useEffect, useMemo, useState } from "react";
import { toProcedureRow } from "../model/procedure-row.presenter";
import type { ProcedureRow, ProcedureRowReferenceData } from "../model/procedure-row.types";
import { useProcedurePeriod } from "./useProcedurePeriod";
import { type MonthOfYear, useUnpaidProcedures } from "./useUnpaidProcedures";
import { useWrittenOffProcedures } from "./useWrittenOffProcedures";

/** #597 — the choice of the status list that shows the written-off procedures (PRO-344). */
export const WRITTEN_OFF = "WRITTEN_OFF";

type UnpaidPeriod = { from: MonthOfYear; to: MonthOfYear };

const monthIndex = ({ month, year }: MonthOfYear) => year * 12 + month;

/** The month `step` months away, if its year is one the page offers (PRC-017). */
function monthAway(
  shown: MonthOfYear,
  step: number,
  yearRange: { min: number; max: number },
): MonthOfYear | null {
  const index = monthIndex(shown) - 1 + step;
  const year = Math.floor(index / 12);
  return year < yearRange.min || year > yearRange.max ? null : { month: (index % 12) + 1, year };
}

/** The month of a date as the backend writes it, `YYYY-MM-DD`. */
const monthOf = (date: string): MonthOfYear => ({
  month: Number(date.slice(5, 7)),
  year: Number(date.slice(0, 4)),
});

const isInMonth = (date: string, shown: MonthOfYear) =>
  monthIndex(monthOf(date)) === monthIndex(shown);

const isMonth = (value: unknown): value is MonthOfYear =>
  typeof value === "object" &&
  value !== null &&
  Number.isInteger((value as MonthOfYear).month) &&
  Number.isInteger((value as MonthOfYear).year);

/** #494 — the session's unpaid period, or January to this month when none is valid. */
function readUnpaidPeriod(): UnpaidPeriod {
  try {
    const saved = JSON.parse(sessionStorage.getItem("procedureUnpaidPeriod") ?? "null");
    if (isMonth(saved?.from) && isMonth(saved?.to)) return saved;
  } catch {
    // A value from another version: the default period below.
  }
  const now = new Date();
  return {
    from: { month: 1, year: now.getFullYear() },
    to: { month: now.getMonth() + 1, year: now.getFullYear() },
  };
}

/**
 * Which procedures the list shows: those of a month (PRO-010), the unpaid ones of a period
 * (PRO-330) or the written-off ones (PRO-344), then the search and the status (PRO-100).
 * `rowsVersion` changes each time `rows` is read again.
 */
export function useShownProcedures(
  rows: ProcedureRow[],
  rowsVersion: number,
  referenceData: ProcedureRowReferenceData,
) {
  const [selectedMonth, setSelectedMonth] = useState(() => {
    const saved = sessionStorage.getItem("procedureSelectedMonth");
    return saved ? parseInt(saved, 10) : new Date().getMonth() + 1;
  });
  const [selectedYear, setSelectedYear] = useState(() => {
    const saved = sessionStorage.getItem("procedureSelectedYear");
    return saved ? parseInt(saved, 10) : new Date().getFullYear();
  });
  // #494 — the unpaid list and its period, kept for the session like the month (PRO-010).
  const [unpaidOnly, setUnpaidOnly] = useState(
    () => sessionStorage.getItem("procedureUnpaidOnly") === "true",
  );
  const [unpaidPeriod, setUnpaidPeriod] = useState<UnpaidPeriod>(readUnpaidPeriod);
  // #597 — the written-off list is kept for the session too; the other statuses are not.
  const [selectedStatus, setSelectedStatus] = useState(() =>
    sessionStorage.getItem("procedureWrittenOffOnly") === "true" ? WRITTEN_OFF : "",
  );
  const writtenOffOnly = selectedStatus === WRITTEN_OFF;
  // One list at a time: the written-off procedures, or the unpaid ones (PRC-015).
  const changeUnpaidOnly = useCallback((on: boolean) => {
    setUnpaidOnly(on);
    if (on) setSelectedStatus((status) => (status === WRITTEN_OFF ? "" : status));
  }, []);
  const changeStatus = useCallback((status: string) => {
    setSelectedStatus(status);
    if (status === WRITTEN_OFF) setUnpaidOnly(false);
  }, []);
  // A first month after the last moves the other one with it: the period stays valid (PRO-333).
  const changeUnpaidPeriod = useCallback((next: UnpaidPeriod) => {
    setUnpaidPeriod((prev) => {
      if (monthIndex(next.from) <= monthIndex(next.to)) return next;
      return next.from !== prev.from
        ? { from: next.from, to: next.from }
        : { from: next.to, to: next.to };
    });
  }, []);
  const [searchTerm, setSearchTerm] = useState("");

  // Persist selected month/year to session storage (PRO-010)
  useEffect(() => {
    sessionStorage.setItem("procedureSelectedMonth", selectedMonth.toString());
    sessionStorage.setItem("procedureSelectedYear", selectedYear.toString());
  }, [selectedMonth, selectedYear]);

  useEffect(() => {
    sessionStorage.setItem("procedureUnpaidOnly", String(unpaidOnly));
    sessionStorage.setItem("procedureUnpaidPeriod", JSON.stringify(unpaidPeriod));
    sessionStorage.setItem("procedureWrittenOffOnly", String(writtenOffOnly));
  }, [unpaidOnly, unpaidPeriod, writtenOffOnly]);

  // Filter rows by selected period
  const { yearRange, filteredRows: periodFilteredRows } = useProcedurePeriod(
    rows,
    selectedMonth,
    selectedYear,
  );

  // #494 — the unpaid procedures of the period, read again whenever a procedure changes.
  const { unpaid, loading: unpaidLoading } = useUnpaidProcedures(
    unpaidOnly,
    unpaidPeriod,
    rowsVersion,
  );
  const unpaidRows = useMemo(
    () => unpaid.map((line) => toProcedureRow(line, referenceData)),
    [unpaid, referenceData],
  );

  // #597 — the written-off procedures, whatever their month (PRO-344).
  const { writtenOff, loading: writtenOffLoading } = useWrittenOffProcedures(
    writtenOffOnly,
    rowsVersion,
  );
  const writtenOffRows = useMemo(
    () => writtenOff.map((line) => toProcedureRow(line, referenceData)),
    [writtenOff, referenceData],
  );

  // Apply search + status filters on top of period filter (PRO-100)
  const shownRows = useMemo(() => {
    let result = writtenOffOnly ? writtenOffRows : unpaidOnly ? unpaidRows : periodFilteredRows;

    const term = searchTerm.trim().toLowerCase();
    if (term) {
      result = result.filter(
        (row) =>
          (row.patientName?.toLowerCase().includes(term) ?? false) ||
          (row.procedureName?.toLowerCase().includes(term) ?? false) ||
          (row.fundName?.toLowerCase().includes(term) ?? false) ||
          (row.ssn?.toLowerCase().includes(term) ?? false),
      );
    }

    if (selectedStatus && !writtenOffOnly) {
      result = result.filter((row) => (row.status?.toUpperCase() ?? "NONE") === selectedStatus);
    }

    return result;
  }, [
    writtenOffOnly,
    writtenOffRows,
    unpaidOnly,
    unpaidRows,
    periodFilteredRows,
    searchTerm,
    selectedStatus,
  ]);

  const isMonthShown = useCallback(
    (date: string) =>
      unpaidOnly || writtenOffOnly || isInMonth(date, { month: selectedMonth, year: selectedYear }),
    [unpaidOnly, writtenOffOnly, selectedMonth, selectedYear],
  );
  const showMonthOf = useCallback((date: string) => {
    const { month, year } = monthOf(date);
    setSelectedMonth(month);
    setSelectedYear(year);
    setUnpaidOnly(false);
    setSearchTerm("");
    setSelectedStatus("");
  }, []);

  const showMonth = useCallback(({ month, year }: MonthOfYear) => {
    setSelectedMonth(month);
    setSelectedYear(year);
  }, []);
  const shownMonth = { month: selectedMonth, year: selectedYear };

  return {
    /** #1242 — whether the month chosen is no reason for a procedure of that date to be out. */
    isMonthShown,
    /** #1242 — shows every procedure of the month of `date`, with no search and no filter. */
    showMonthOf,
    shownRows,
    isLoading: (unpaidOnly && unpaidLoading) || (writtenOffOnly && writtenOffLoading),
    isFiltered: searchTerm.trim().length > 0 || (selectedStatus !== "" && !writtenOffOnly),
    unpaidOnly,
    writtenOffOnly,
    /** What the header shows and changes. */
    filters: {
      selectedMonth,
      selectedYear,
      yearRange,
      onMonthChange: setSelectedMonth,
      onYearChange: setSelectedYear,
      previousMonth: monthAway(shownMonth, -1, yearRange),
      nextMonth: monthAway(shownMonth, 1, yearRange),
      onMonthShown: showMonth,
      selectedStatus,
      onStatusChange: changeStatus,
      searchTerm,
      onSearchChange: setSearchTerm,
      unpaidOnly,
      onUnpaidOnlyChange: changeUnpaidOnly,
      unpaidPeriod,
      onUnpaidPeriodChange: changeUnpaidPeriod,
      writtenOffOnly,
    },
  };
}
