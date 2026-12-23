import type { MonthlyTable, YearMetrics } from "@/bindings";

type Month = MonthlyTable["months"][number];

const sum = (values: number[]) => values.reduce((total, value) => total + value, 0);

/** Twelve empty months of `categoryCount` categories, `months` (1 to 12) set over them, totalled. */
export function makeMonthlyTable(
  categoryCount = 1,
  months: Record<number, Omit<Month, "total">> = {},
  patient_count = 0,
): MonthlyTable {
  const amounts = Array.from({ length: categoryCount }, () => 0);
  const all: Month[] = Array.from({ length: 12 }, (_, i) => {
    const month = months[i + 1] ?? { patient_count: 0, procedure_count: 0, amounts };
    return { ...month, total: sum(month.amounts) };
  });
  return {
    patient_count,
    procedure_count: sum(all.map((month) => month.procedure_count)),
    amounts: amounts.map((_, c) => sum(all.map((month) => month.amounts[c] ?? 0))),
    total: sum(all.map((month) => month.total)),
    months: all,
  };
}

export function makeYearMetrics(overrides?: Partial<YearMetrics>): YearMetrics {
  return {
    year: 2026,
    procedures: makeMonthlyTable(),
    payments: makeMonthlyTable(),
    ...overrides,
  };
}
