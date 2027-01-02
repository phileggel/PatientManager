import { useMemo } from "react";
import { readIsoDay } from "@/ui/format/formatters";
import type { ProcedureRow } from "../model/procedure-row.types";

export function useProcedurePeriod(
  procedures: ProcedureRow[],
  selectedMonth: number,
  selectedYear: number,
) {
  // Calculate year range based on procedures
  const yearRange = useMemo(() => {
    const currentYear = new Date().getFullYear();

    const validYears = procedures
      .map((row) => row.procedureDate)
      .filter((date): date is string => date !== null && date.length > 0)
      .map((date) => readIsoDay(date)?.getFullYear() ?? null)
      .filter((year): year is number => year !== null);

    // If no procedures have valid dates, use current year range
    if (validYears.length === 0) {
      return { min: currentYear - 1, max: currentYear };
    }

    const minYear = Math.min(...validYears);
    // A later year is offered too, a mistyped one included: its procedure stays reachable (#1162).
    return { min: minYear - 1, max: Math.max(currentYear, ...validYears) };
  }, [procedures]);

  // Filter rows by selected month/year
  const filteredRows = useMemo(() => {
    const periodKey = `${selectedYear}-${selectedMonth.toString().padStart(2, "0")}`;

    return procedures.filter((row) => {
      // For drafts, filter by draftPeriod (separate from actual procedureDate)
      if (row.isDraft && row.draftPeriod) {
        return row.draftPeriod === periodKey;
      }

      // For saved procedures, filter by procedureDate
      if (!row.procedureDate) return false;
      return row.procedureDate.startsWith(periodKey);
    });
  }, [procedures, selectedMonth, selectedYear]);

  return { yearRange, filteredRows };
}
