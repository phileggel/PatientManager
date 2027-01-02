import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { formatShortDate, readIsoDay } from "@/ui/format/formatters";

// The calendar's width (w-64), and its height for a month over six weeks, the tallest.
const CALENDAR_WIDTH = 256;
const CALENDAR_HEIGHT = 340;

/** A complete ISO date (YYYY-MM-DD), the only value shown reformatted. */
const ISO_DATE = /^\d{4}-\d{2}-\d{2}$/;

function getDaysInMonth(date: Date): number {
  return new Date(date.getFullYear(), date.getMonth() + 1, 0).getDate();
}

/** How many days of the first week come before the month's first one: the week starts on Monday. */
function getDaysBeforeMonth(date: Date): number {
  return (new Date(date.getFullYear(), date.getMonth(), 1).getDay() + 6) % 7;
}

function toIsoDate(date: Date): string {
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${month}-${day}`;
}

/**
 * useDateField - Logic for the DateField component.
 *
 * Manages display/storage date format conversion, calendar visibility,
 * fixed-position calculation to avoid viewport overflow, and day selection.
 */
export function useDateField(
  value: string | number | readonly string[] | undefined,
  onChange: ((e: React.ChangeEvent<HTMLInputElement>) => void) | undefined,
  locale: string,
) {
  const [showCalendar, setShowCalendar] = useState(false);
  const [calendarPos, setCalendarPos] = useState<CSSProperties>({});
  const [displayValue, setDisplayValue] = useState("");
  const [currentMonth, setCurrentMonth] = useState(new Date());
  const inputRef = useRef<HTMLInputElement>(null);
  const closing = useRef<ReturnType<typeof setTimeout>>(undefined);

  // Format ISO date (YYYY-MM-DD) to locale string (e.g., DD/MM/YYYY for fr-FR)
  const formatDateForDisplay = useCallback(
    (isoDate: string | number | readonly string[] | undefined): string => {
      if (!isoDate) return "";
      const dateStr = String(isoDate);
      // A partial text the user is typing is shown as typed (#452)
      if (!ISO_DATE.test(dateStr)) return dateStr;
      return formatShortDate(dateStr, locale);
    },
    [locale],
  );

  // Parse locale string (e.g., DD/MM/YYYY) to ISO date (YYYY-MM-DD)
  const formatDateForStorage = useCallback(
    (displayDate: string): string => {
      if (!displayDate) return "";
      const localeObj = new Intl.DateTimeFormat(locale);
      const parts = localeObj.formatToParts(new Date());
      const dateParts = displayDate.split(/[/-]/);
      if (dateParts.length !== 3) return "";

      const pattern = parts
        .filter((p) => ["day", "month", "year"].includes(p.type))
        .map((p) => p.type);

      const isoYear = dateParts[pattern.indexOf("year")] ?? "";
      const isoMonth = (dateParts[pattern.indexOf("month")] ?? "").padStart(2, "0");
      const isoDay = (dateParts[pattern.indexOf("day")] ?? "").padStart(2, "0");

      return `${isoYear}-${isoMonth}-${isoDay}`;
    },
    [locale],
  );

  // Sync display value when ISO value changes from outside (controlled component)
  useEffect(() => {
    if (value !== undefined) {
      setDisplayValue(formatDateForDisplay(value));
      if (value && ISO_DATE.test(String(value))) {
        const [year, month] = String(value).split("-") as [string, string];
        setCurrentMonth(new Date(parseInt(year, 10), parseInt(month, 10) - 1, 1));
      }
    }
  }, [value, formatDateForDisplay]);

  // Open calendar and compute fixed position based on input bounding rect
  const openCalendar = () => {
    // Asked for again while the field left a moment ago still waits to close it.
    clearTimeout(closing.current);
    if (inputRef.current) {
      const rect = inputRef.current.getBoundingClientRect();
      const gap = 4;

      let left = rect.left;

      if (left + CALENDAR_WIDTH > window.innerWidth - 8) {
        left = window.innerWidth - CALENDAR_WIDTH - 8;
      }
      // With no room below, it is held by its bottom: it ends just above the field, whatever
      // the number of weeks.
      const fitsBelow = rect.bottom + gap + CALENDAR_HEIGHT <= window.innerHeight - 8;

      setCalendarPos({
        left,
        top: fitsBelow ? rect.bottom + gap : "auto",
        bottom: fitsBelow ? "auto" : window.innerHeight - rect.top + gap,
      });
    }
    setShowCalendar(true);
  };

  const closeCalendar = () => {
    clearTimeout(closing.current);
    closing.current = setTimeout(() => setShowCalendar(false), 200);
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      openCalendar();
    } else if (e.key === "Escape" && showCalendar) {
      // The calendar alone closes: the window behind would take the key too.
      e.preventDefault();
      e.stopPropagation();
      setShowCalendar(false);
    }
  };

  const isChosen = (date: Date) => toIsoDate(date) === value;

  const clearDate = () => {
    setDisplayValue("");
    setShowCalendar(false);
    onChange?.({ target: { value: "" } } as React.ChangeEvent<HTMLInputElement>);
  };

  const handleInputChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const newDisplayValue = e.target.value;
    setDisplayValue(newDisplayValue);

    // The form gets what the field shows: empty, a complete date in ISO form, or the
    // text as typed when it is partial (#452) or no existing day (#1333), which the backend
    // refuses as an invalid date
    const isoDate = formatDateForStorage(newDisplayValue);
    const isDay = ISO_DATE.test(isoDate) && readIsoDay(isoDate) !== null;
    onChange?.({
      ...e,
      target: { ...e.target, value: isDay ? isoDate : newDisplayValue },
    } as React.ChangeEvent<HTMLInputElement>);
  };

  const handleDateSelect = (date: Date) => {
    const isoDate = toIsoDate(date);
    setDisplayValue(formatDateForDisplay(isoDate));
    setShowCalendar(false);
    onChange?.({ target: { value: isoDate } } as React.ChangeEvent<HTMLInputElement>);
    inputRef.current?.blur();
  };

  const monthYear = new Intl.DateTimeFormat(locale, {
    month: "long",
    year: "numeric",
  }).format(currentMonth);

  return {
    displayValue,
    showCalendar,
    calendarPos,
    currentMonth,
    setCurrentMonth,
    inputRef,
    monthYear,
    openCalendar,
    closeCalendar,
    handleKeyDown,
    clearDate,
    handleInputChange,
    handleDateSelect,
    getDaysInMonth,
    getDaysBeforeMonth,
    isChosen,
  };
}
