import { useMemo, useState } from "react";
import { useFuzzySearch } from "@/lib/useFuzzySearch";

/**
 * useComboboxField - Logic for the generic ComboboxField component.
 *
 * Manages the text query, fuzzy-filtered suggestions, and resolves the
 * display label from the currently selected id.
 *
 * `priorityKey` is an optional opt-in: when set, items whose
 * `item[priorityKey]` field is truthy are surfaced before items where it
 * is falsy, after an exact match, preserving Fuse's intra-bucket match-score order.
 */
export function useComboboxField<T extends object>(
  items: T[],
  displayKey: keyof T,
  idKey: keyof T,
  selectedId: string,
  searchKeys?: (keyof T)[],
  priorityKey?: keyof T,
) {
  const [query, setQuery] = useState("");

  const keys = searchKeys ? searchKeys.map(String) : [String(displayKey)];
  const filteredItems = useFuzzySearch(query, items, keys, { priorityKey });

  const displayValue = useMemo(() => {
    if (!selectedId) return "";
    const found = items.find((item) => String(item[idKey]) === selectedId);
    return found ? String(found[displayKey]) : "";
  }, [items, idKey, displayKey, selectedId]);

  // PRO-150: the dropdown opens from two characters; a search that finds nothing says so.
  const isNoResult = query.length >= 2 && filteredItems.length === 0;

  return { query, setQuery, filteredItems, displayValue, isNoResult };
}
