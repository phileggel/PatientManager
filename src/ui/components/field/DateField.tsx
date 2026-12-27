import { ChevronLeft, ChevronRight, X } from "lucide-react";
import type { InputHTMLAttributes } from "react";
import { useTranslation } from "react-i18next";

import { useDateField } from "./useDateField";

interface DateFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "type"> {
  id: string;
  label: string;
  error?: string;
  locale?: string;
}

/**
 * DateField - M3 Design System Date Input Component
 *
 * Modern date input field with custom calendar popup, label and optional error message.
 * Uses ISO format (YYYY-MM-DD) internally, displays in locale format (DD/MM/YYYY for fr-FR).
 * Calendar uses fixed positioning calculated from input bounding rect to avoid viewport overflow.
 *
 * @example
 * <DateField
 *   id="paymentDate"
 *   label="Payment Date *"
 *   value="2026-02-20"
 *   onChange={(e) => setDate(e.target.value)}
 *   error={errors.date}
 * />
 */
export function DateField({
  id,
  label,
  error,
  value,
  onChange,
  locale = "fr-FR",
  className = "",
  disabled = false,
  ...props
}: DateFieldProps) {
  const { t } = useTranslation("common");
  const {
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
  } = useDateField(value, onChange, locale);

  const renderCalendar = () => {
    const daysInMonth = getDaysInMonth(currentMonth);
    const daysBefore = getDaysBeforeMonth(currentMonth);
    const days = [];

    for (let i = 0; i < daysBefore; i++) {
      days.push(<div key={`empty-${i}`} className="h-9" />);
    }

    for (let day = 1; day <= daysInMonth; day++) {
      const date = new Date(currentMonth.getFullYear(), currentMonth.getMonth(), day);
      const isToday = new Date().toDateString() === date.toDateString();
      const chosen = isChosen(date);
      let look = "text-m3-on-surface hover:bg-m3-surface-container";
      if (isToday) look = "border border-m3-primary text-m3-primary";
      if (chosen) look = "bg-m3-primary text-m3-on-primary";
      days.push(
        <button
          id={`${id}-day-${day}`}
          key={day}
          type="button"
          tabIndex={-1}
          aria-pressed={chosen}
          aria-current={isToday ? "date" : undefined}
          onMouseDown={(e) => {
            e.preventDefault();
            handleDateSelect(date);
          }}
          className={`h-9 rounded-full text-xs font-medium transition-colors cursor-pointer ${look}`}
        >
          {day}
        </button>,
      );
    }

    return days;
  };

  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="m3-input-label">
        {label}
      </label>
      <div className="relative">
        <input
          ref={inputRef}
          id={id}
          type="text"
          className={`m3-input w-full pr-8 ${error ? "border-m3-error" : ""} ${className}`}
          value={displayValue}
          onChange={handleInputChange}
          // Not on focus: the keyboard goes through the field with nothing over the others.
          onClick={openCalendar}
          onKeyDown={handleKeyDown}
          onBlur={closeCalendar}
          disabled={disabled}
          placeholder={t("field.date_placeholder")}
          {...props}
        />
        {displayValue && !disabled && (
          <button
            id={`${id}-clear`}
            type="button"
            aria-label={t("field.clear_aria_label")}
            // The mouse leaves the focus where it is; the keyboard gives it back to the
            // field, since the button goes with the text.
            onMouseDown={(e) => e.preventDefault()}
            onClick={(e) => {
              if (document.activeElement === e.currentTarget) inputRef.current?.focus();
              clearDate();
            }}
            className="absolute right-2 top-1/2 -translate-y-1/2 text-m3-on-surface-variant hover:text-m3-on-surface transition-colors"
          >
            <X size={14} />
          </button>
        )}
        {showCalendar && !disabled && (
          // popover="manual" promotes the calendar into the browser top
          // layer so it paints above native <dialog> modals (ADR-008) —
          // unlike showModal(), showPopover() neither steals focus nor
          // inerts the page, so the blur-based close keeps working.
          // Engines without the Popover API fall back to a plain fixed div.
          // It stays inside the field: a window makes all that is outside it
          // inert, and a click would go through to what is behind (#1155).
          // Its buttons are for the mouse: Tab goes on to the next field.
          <div
            ref={(node) => {
              if (node?.showPopover) {
                try {
                  if (!node.matches(":popover-open")) node.showPopover();
                } catch {
                  // Popover API unsupported — plain fixed positioning applies.
                }
              }
            }}
            popover="manual"
            onMouseDown={(e) => e.preventDefault()}
            role="dialog"
            style={{ right: "auto", ...calendarPos }}
            className="fixed m-0 border-0 bg-m3-surface-container-lowest rounded-2xl shadow-elevation-3 p-3 w-64"
          >
            <div className="flex items-center justify-between mb-3">
              <button
                id={`${id}-previous-month`}
                type="button"
                tabIndex={-1}
                aria-label={t("field.previous_month")}
                onClick={() =>
                  setCurrentMonth(new Date(currentMonth.getFullYear(), currentMonth.getMonth() - 1))
                }
                className="p-1.5 hover:bg-m3-surface-variant rounded-xl transition-colors"
              >
                <ChevronLeft size={18} className="text-m3-on-surface" />
              </button>
              <span className="text-xs font-medium text-m3-on-surface flex-1 text-center">
                {monthYear}
              </span>
              <button
                id={`${id}-next-month`}
                type="button"
                tabIndex={-1}
                aria-label={t("field.next_month")}
                onClick={() =>
                  setCurrentMonth(new Date(currentMonth.getFullYear(), currentMonth.getMonth() + 1))
                }
                className="p-1.5 hover:bg-m3-surface-variant rounded-xl transition-colors"
              >
                <ChevronRight size={18} className="text-m3-on-surface" />
              </button>
            </div>

            <div id={`${id}-weekdays`} className="grid grid-cols-7 gap-0.5 mb-2">
              {Array.from({ length: 7 }, (_, i) => {
                const date = new Date(1970, 0, 5 + i);
                const dayLabel = new Intl.DateTimeFormat(locale, { weekday: "narrow" }).format(
                  date,
                );
                return (
                  <div
                    key={date.toISOString()}
                    className="h-9 flex items-center justify-center text-xs font-medium text-m3-on-surface-variant"
                  >
                    {dayLabel.toUpperCase()}
                  </div>
                );
              })}
            </div>

            <div id={`${id}-days`} className="grid grid-cols-7 gap-0.5">
              {renderCalendar()}
            </div>
          </div>
        )}
      </div>
      {error && (
        <p role="alert" className="text-xs text-m3-error mt-1 ml-1">
          {error}
        </p>
      )}
    </div>
  );
}
