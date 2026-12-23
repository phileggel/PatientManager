import type { MonthlyTable, YearMetrics } from "@/bindings";

/** Twelve empty months of `categoryCount` categories, `months` (1 to 12) set over them. */
export function makeMonthlyTable(
  categoryCount = 1,
  months: Record<number, MonthlyTable["months"][number]> = {},
  patient_count = 0,
): MonthlyTable {
  return {
    patient_count,
    months: Array.from(
      { length: 12 },
      (_, i) =>
        months[i + 1] ?? {
          patient_count: 0,
          procedure_count: 0,
          amounts: Array.from({ length: categoryCount }, () => 0),
        },
    ),
  };
}

export function makeYearMetrics(overrides?: Partial<YearMetrics>): YearMetrics {
  return {
    year: 2026,
    procedure_count: 0,
    procedures: makeMonthlyTable(),
    payments: makeMonthlyTable(),
    ...overrides,
  };
}
