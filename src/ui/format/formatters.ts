import { useTranslation } from "react-i18next";
import { toEuros, toThousandths } from "./amount";

const LOCALE_MAP: Record<string, string> = {
  fr: "fr-FR",
  en: "en-GB",
};

function getIntlLocale(lang: string): string {
  return LOCALE_MAP[lang] ?? "fr-FR";
}

/**
 * A `YYYY-MM-DD` as that day where the user is, `null` when it is not one. `new Date(iso)`
 * reads midnight UTC instead, the day before west of it (#1146).
 */
export function readIsoDay(iso: string): Date | null {
  const parts = iso.split("-");
  const [y, m, d] = parts.map(Number);
  if (parts.length !== 3 || !y || !m || !d || m > 12 || d > 31) return null;
  const day = new Date(y, m - 1, d);
  day.setFullYear(y, m - 1, d); // The constructor reads a year below 100 as 19xx.
  // 31 November rolls over to 1 December: it is no day.
  return day.getDate() === d ? day : null;
}

/**
 * Format an ISO `YYYY-MM-DD` date as a locale-aware short date.
 * Falls back to the raw ISO string if parsing fails.
 *
 * `locale` is a BCP47 tag (`fr-FR`, `en-GB`, …). Component callers
 * generally use `useFormatters().formatDate(iso)` instead.
 */
export function formatShortDate(iso: string, locale: string): string {
  const day = readIsoDay(iso);
  if (!day) return iso;
  try {
    return new Intl.DateTimeFormat(locale, {
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
    }).format(day);
  } catch {
    return iso;
  }
}

/**
 * Format an amount stored in thousandths-of-a-euro as a locale-aware
 * currency string, e.g. `100,00 €` (fr) / `€100.00` (en). Always renders
 * exactly two fraction digits so the output is stable for table alignment.
 *
 * `locale` is a BCP47 tag. Component callers generally use
 * `useFormatters().formatCurrency(thousandths)` instead.
 */
export function formatCurrency(thousandths: number, locale: string): string {
  return new Intl.NumberFormat(locale, {
    style: "currency",
    currency: "EUR",
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  }).format(toEuros(thousandths));
}

/**
 * The local calendar day as `YYYY-MM-DD` (#606): the day the user lives in,
 * not the UTC one, which is still yesterday just after local midnight.
 */
export function todayIsoDate(now: Date = new Date()): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

/**
 * The first day of a window of `days` days before today, as `YYYY-MM-DD`: a day is in the
 * window when its text is not before it, at any hour.
 */
export function oldestDayOfWindow(days: number, now: Date): string {
  return todayIsoDate(new Date(now.getFullYear(), now.getMonth(), now.getDate() - days));
}

/**
 * A `YYYY-MM` month as its capitalised name and year in the locale
 * ("Octobre 2026", "October 2026"); the input as is when it is not one.
 */
export function formatMonth(isoMonth: string, locale: string): string {
  const [y, m] = isoMonth.split("-").map(Number);
  if (!y || !m || m > 12) return isoMonth;
  const text = new Intl.DateTimeFormat(locale, { month: "long", year: "numeric" }).format(
    new Date(y, m - 1, 1),
  );
  return text.charAt(0).toLocaleUpperCase(locale) + text.slice(1);
}

/**
 * Hook providing locale-aware formatters for currency, dates and numbers.
 * Re-renders automatically when the i18n language changes.
 */
export function useFormatters() {
  const { i18n } = useTranslation();
  const intlLocale = getIntlLocale(i18n.language);

  return {
    formatCurrency: (thousandths: number) => formatCurrency(thousandths, intlLocale),
    formatEuros: (euros: number) => formatCurrency(toThousandths(euros), intlLocale),
    formatDate: (isoDate: string) => (isoDate ? formatShortDate(isoDate, intlLocale) : ""),
    formatNumber: (n: number) => new Intl.NumberFormat(intlLocale).format(n),
    formatMonth: (isoMonth: string) => formatMonth(isoMonth, intlLocale),
    locale: intlLocale,
  };
}
