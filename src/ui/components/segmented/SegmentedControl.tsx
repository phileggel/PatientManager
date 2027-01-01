import { Check } from "lucide-react";

export interface SegmentedOption<T extends string> {
  value: T;
  /** The segment's visible text (already translated). */
  label: string;
}

interface SegmentedControlProps<T extends string> {
  /** Stable id; F25 — `{feature}-{component}-{role}`; each segment adds `-{value}`. */
  id: string;
  /** The group's name for a screen reader (already translated). */
  label: string;
  options: readonly SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  disabled?: boolean;
}

/**
 * SegmentedControl — one choice among a few views of the same list (#744). The
 * track and the chosen segment are told apart by tone, not by a border (DS4).
 */
export function SegmentedControl<T extends string>({
  id,
  label,
  options,
  value,
  onChange,
  disabled,
}: SegmentedControlProps<T>) {
  return (
    <fieldset
      id={id}
      disabled={disabled}
      aria-label={label}
      className="m-0 flex min-w-0 shrink-0 gap-1 rounded-full border-0 bg-m3-surface-container-high p-1"
    >
      {options.map((option) => {
        const chosen = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            id={`${id}-${option.value}`}
            aria-pressed={chosen}
            onClick={() => onChange(option.value)}
            className={`flex flex-1 items-center justify-center gap-2 rounded-full px-4 py-1.5 text-sm font-medium transition-colors ${
              chosen
                ? "bg-m3-secondary-container text-m3-on-secondary-container shadow-elevation-1"
                : "text-m3-on-surface-variant hover:bg-m3-on-surface/5"
            }`}
          >
            {chosen && <Check size={16} aria-hidden="true" />}
            {option.label}
          </button>
        );
      })}
    </fieldset>
  );
}
