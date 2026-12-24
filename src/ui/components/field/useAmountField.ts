import { useCallback, useEffect, useRef, useState } from "react";
import { roundToCent } from "@/ui/format/amount";

/**
 * useAmountField - Logic for the AmountField component.
 *
 * Manages locale-aware formatting (number → display string) and parsing
 * (display string → number) using Intl.NumberFormat.
 * Syncs display value when the value prop changes from outside (controlled).
 * Hands over what is typed rounded to the cent (NUM-010), and shows it on blur
 * ("42,5" → "42,50", "42,505" → "42,51"). A null is an empty field or a text that is no
 * amount (NUM-012): `isUnread` tells the second.
 */
export function useAmountField(
  value: number | null,
  onChange: (value: number | null, isUnread: boolean) => void,
  locale: string,
) {
  const [displayValue, setDisplayValue] = useState(
    value != null ? formatAmount(value, locale) : "",
  );

  // Ref to read displayValue in the effect without adding it as a dependency.
  // This avoids re-syncing on every user keystroke while still responding to external changes.
  const displayRef = useRef(displayValue);
  displayRef.current = displayValue;

  // Sync display value only when the value changes from outside (not from user typing).
  // Comparing parsed displayValue vs incoming value avoids overwriting mid-input.
  useEffect(() => {
    const currentParsed = displayRef.current ? parseAmount(displayRef.current, locale) : null;
    if (value !== currentParsed) {
      setDisplayValue(value != null ? formatAmount(value, locale) : "");
    }
  }, [value, locale]);

  const handleChange = useCallback(
    (e: React.ChangeEvent<HTMLInputElement>) => {
      const parts = new Intl.NumberFormat(locale).formatToParts(1.1);
      const decimal = parts.find((p) => p.type === "decimal")?.value ?? ".";
      // Normalize numpad "." to locale decimal separator (e.g. "," in fr-FR)
      const raw = decimal !== "." ? e.target.value.replace(".", decimal) : e.target.value;
      setDisplayValue(raw);
      const parsed = parseAmount(raw, locale);
      onChange(parsed, parsed === null && raw.trim() !== "");
    },
    [onChange, locale],
  );

  const handleBlur = useCallback(() => {
    if (!displayValue) return;
    const parsed = parseAmount(displayValue, locale);
    // Typing already handed the amount over; one only passed through is left as it is.
    if (parsed != null) setDisplayValue(formatAmount(parsed, locale));
  }, [displayValue, locale]);

  const clearAmount = useCallback(() => {
    setDisplayValue("");
    onChange(null, false);
  }, [onChange]);

  const placeholder = formatAmount(0, locale);

  return { displayValue, placeholder, handleChange, handleBlur, clearAmount };
}

function formatAmount(value: number, locale: string): string {
  return new Intl.NumberFormat(locale, {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  }).format(value);
}

const IS_NUMBER = /^-?(\d+\.?\d*|\.\d+)$/;

function parseAmount(raw: string, locale: string): number | null {
  const parts = new Intl.NumberFormat(locale).formatToParts(1234.5);
  const group = parts.find((p) => p.type === "group")?.value ?? "";
  const decimal = parts.find((p) => p.type === "decimal")?.value ?? ".";

  // NUM-011 — any space between digits is ignored, the locale's own mark or not.
  const normalized = raw.replace(/\s/g, "").replaceAll(group, "").replace(decimal, ".");

  // The whole text is a number, or there is none: "12abc" is not 12.
  return IS_NUMBER.test(normalized) ? roundToCent(Number(normalized)) : null;
}
