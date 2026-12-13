export const getMonthName = (month: number, locale: string): string => {
  return new Date(2026, month - 1).toLocaleString(locale, { month: "long" });
};
