import { X } from "lucide-react";
import { useRef } from "react";
import { useTranslation } from "react-i18next";

import { useAmountField } from "./useAmountField";

interface AmountFieldProps {
  id: string;
  label: string;
  value: number | null;
  /** `isUnread`: the value is null because the text typed is no amount, not because it is empty. */
  onChange: (value: number | null, isUnread: boolean) => void;
  error?: string;
  disabled?: boolean;
  /** Said to assistive tools; the form that reads the amount refuses a missing one. */
  required?: boolean;
  locale?: string;
  /** The input's accessible name when the visible label is empty (a row of a table-like form). */
  ariaLabel?: string;
}

/**
 * AmountField - M3 Design System Amount Input Component
 *
 * Locale-aware decimal input field. Accepts and emits number | null internally
 * while displaying a locale-formatted string (e.g., "42,50" in fr-FR).
 * Normalizes display on blur. Provides a clear [X] button when a value is set.
 *
 * Internal: number | null (e.g., 42.5)
 * Display:  locale string (e.g., "42,50" for fr-FR, "42.50" for en-US)
 *
 * @example
 * <AmountField
 *   id="procedure-form-amount"
 *   label="Amount"
 *   value={amount}
 *   onChange={setAmount}
 *   error={errors.amount}
 * />
 */
export function AmountField({
  id,
  label,
  value,
  onChange,
  error,
  disabled = false,
  required,
  locale = "fr-FR",
  ariaLabel,
}: AmountFieldProps) {
  const { t } = useTranslation("common");
  const inputRef = useRef<HTMLInputElement>(null);
  const { displayValue, placeholder, handleChange, handleBlur, clearAmount } = useAmountField(
    value,
    onChange,
    locale,
  );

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
          inputMode="decimal"
          className={`m3-input w-full pr-8 ${error ? "border-m3-error" : ""}`}
          value={displayValue}
          onChange={handleChange}
          onBlur={handleBlur}
          disabled={disabled}
          placeholder={placeholder}
          aria-label={ariaLabel}
          aria-required={required}
        />
        {displayValue && !disabled && (
          <button
            id={`${id}-clear`}
            type="button"
            // The mouse leaves the focus where it is; the keyboard gives it back to the
            // field, since the button goes with the text.
            onMouseDown={(e) => e.preventDefault()}
            onClick={(e) => {
              if (document.activeElement === e.currentTarget) inputRef.current?.focus();
              clearAmount();
            }}
            className="absolute right-2 top-1/2 -translate-y-1/2 text-m3-on-surface-variant hover:text-m3-on-surface transition-colors"
            aria-label={t("field.clear_aria_label")}
          >
            <X size={14} />
          </button>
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
