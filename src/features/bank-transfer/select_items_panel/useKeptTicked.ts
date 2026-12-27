import { useState } from "react";

/** What keeps a ticked item out of the list: the typed text, or the 7 days before the date. */
type KeptOutBy = "search" | "days";

/** #1193 — told only when it is known: not before the date is typed or the list is read. */
export function keptOutBy(list: {
  isExpanded: boolean;
  typed: string;
  needsDate: boolean;
  loading: boolean;
  loadFailed: boolean;
}): KeptOutBy | null {
  if (list.needsDate || list.loading || list.loadFailed) return null;
  if (!list.isExpanded) return "days";
  return list.typed.trim() ? "search" : null;
}

/**
 * The ticked items the list does not show, once the date has changed (#1163) or a text is
 * typed (#1193): they stay visible until they are unticked, for a save links every ticked item.
 */
export function useKeptTicked<T>(
  listed: T[],
  selectedIds: string[],
  idOf: (item: T) => string,
): { kept: T[]; remember: (item: T) => void } {
  const [ticked, setTicked] = useState<T[]>([]);
  const listedIds = new Set(listed.map(idOf));

  return {
    kept: ticked.filter((item) => selectedIds.includes(idOf(item)) && !listedIds.has(idOf(item))),
    remember: (item) =>
      setTicked((prev) => [...prev.filter((other) => idOf(other) !== idOf(item)), item]),
  };
}
