import { Combobox, ComboboxInput, ComboboxOption, ComboboxOptions } from "@headlessui/react";
import { type KeyboardEvent, useMemo } from "react";
import { useComboboxField } from "./useComboboxField";

interface ComboboxFieldProps<T extends object> {
  id: string;
  label: string;
  items: T[];
  displayKey: keyof T;
  idKey: keyof T;
  value: string;
  onChange: (id: string) => void;
  placeholder?: string;
  searchKeys?: (keyof T)[];
  /**
   * Optional opt-in: items whose `item[priorityKey]` field is truthy are
   * surfaced above items where it is falsy, after an exact match, preserving fuzzy match-score
   * order within each bucket. Use to promote complete items (e.g. patients
   * with an SSN, funds with an identifier) over incomplete ones.
   */
  priorityKey?: keyof T;
  error?: string;
  disabled?: boolean;
  onCreateNew?: (query: string) => void;
  createLabel?: string;
  /** Optional neutral message shown in the dropdown when the search finds nothing. */
  noResultLabel?: (query: string) => string;
  /** Keeps the label for screen readers only, when the row already says what
   *  the field is (#697). */
  hideLabel?: boolean;
  /** Emptying the field removes the value (`onChange("")`); without it, the field shows
   *  the value again once left. */
  isClearable?: boolean;
}

const CREATE_MARKER = "@@CREATE";
const NO_RESULT_MARKER = "@@NO_RESULT";

/**
 * ComboboxField - M3 Design System Autocomplete + Dropdown field.
 *
 * Generic combobox with fuzzy search, item selection and optional inline
 * "create new" entry. Styling follows the same m3-input / m3-input-label
 * conventions as TextField and SelectField.
 *
 * @example
 * <ComboboxField
 *   id="patient"
 *   label="Patient *"
 *   items={patients}
 *   displayKey="name"
 *   idKey="id"
 *   value={patientId}
 *   onChange={setPatientId}
 *   onCreateNew={(q) => openCreatePatient(q)}
 *   createLabel="+ Create a patient"
 * />
 */
export function ComboboxField<T extends object>({
  id,
  label,
  items,
  displayKey,
  idKey,
  value,
  onChange,
  searchKeys,
  priorityKey,
  placeholder,
  error,
  disabled,
  onCreateNew,
  createLabel,
  noResultLabel,
  hideLabel = false,
  isClearable = false,
}: ComboboxFieldProps<T>) {
  const { query, setQuery, filteredItems, isNoResult } = useComboboxField(
    items,
    displayKey,
    idKey,
    value,
    searchKeys,
    priorityKey,
  );

  const selectedItem = useMemo(
    () => items.find((item) => String(item[idKey]) === value) ?? null,
    [items, idKey, value],
  );

  const hasResults = filteredItems.length > 0;
  const showNoResult = isNoResult && !!noResultLabel;
  const showDropdown = query.length >= 2 && (hasResults || !!onCreateNew || showNoResult);

  // The library counts its list as open from the first change of the text, and keeps Enter and
  // Escape for it. With no list shown they go on to the form and the window: Escape always,
  // Enter once the field is empty and holds nothing, so that no value unseen is sent.
  const releaseKey = (e: KeyboardEvent) => {
    if (showDropdown) return;
    const isEmpty = query === "" && value === "";
    if (e.key === "Escape" || (e.key === "Enter" && isEmpty)) e.stopPropagation();
  };

  const handleChange = (selected: T | typeof CREATE_MARKER | typeof NO_RESULT_MARKER | null) => {
    if (selected === NO_RESULT_MARKER) return;
    if (!selected) {
      // The field was emptied.
      if (isClearable) onChange("");
      return;
    }
    if (selected === CREATE_MARKER) {
      onCreateNew?.(query);
    } else {
      onChange(String((selected as T)[idKey]));
      setQuery("");
    }
  };

  const inputClassName = [
    "m3-input w-full",
    error ? "border-m3-error" : "",
    disabled ? "opacity-50 cursor-not-allowed" : "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className={hideLabel ? "sr-only" : "m3-input-label"}>
        {label}
      </label>

      <Combobox
        disabled={disabled}
        value={selectedItem}
        onChange={handleChange}
        // #1153 — left with nothing picked, the field shows its value again, never the text
        // typed: what it shows is what is saved.
        onClose={() => setQuery("")}
      >
        <div className="relative group" onKeyDownCapture={releaseKey}>
          <ComboboxInput
            id={id}
            className={inputClassName}
            displayValue={(item: T | null) => query || (item ? String(item[displayKey]) : "")}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={placeholder}
            autoComplete="off"
          />

          {showDropdown && (
            <ComboboxOptions
              // #1362 — modal, the library's default, makes the rest of the page inert: a click
              // elsewhere would only close the list.
              modal={false}
              anchor={{ to: "bottom start", gap: "4px" }}
              className="z-50 w-[var(--input-width)] bg-m3-surface border border-m3-outline/20 shadow-elevation-3 rounded-lg py-1 overflow-auto max-h-48"
            >
              {showNoResult && (
                <ComboboxOption
                  id={`${id}-no-result`}
                  value={NO_RESULT_MARKER}
                  disabled
                  className="px-4 py-2 text-sm italic text-m3-on-surface-variant"
                >
                  {noResultLabel(query)}
                </ComboboxOption>
              )}

              {filteredItems.slice(0, 6).map((item) => (
                <ComboboxOption
                  key={String(item[idKey])}
                  value={item}
                  className="px-4 py-2 text-sm text-m3-on-surface cursor-pointer data-[focus]:bg-m3-primary/10 data-[focus]:text-m3-primary"
                >
                  {String(item[displayKey])}
                </ComboboxOption>
              ))}

              {onCreateNew && (
                <ComboboxOption
                  id={`${id}-create`}
                  value={CREATE_MARKER}
                  className={`px-4 py-2 text-sm font-medium text-m3-primary cursor-pointer data-[focus]:bg-m3-primary/10 ${hasResults || showNoResult ? "border-t border-m3-outline/10" : ""}`}
                >
                  {createLabel}
                </ComboboxOption>
              )}
            </ComboboxOptions>
          )}
        </div>
      </Combobox>

      {error && (
        <p role="alert" className="text-xs text-m3-error mt-1 ml-1">
          {error}
        </p>
      )}
    </div>
  );
}
