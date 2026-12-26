import { useState } from "react";

/**
 * #1163 — the ticked items the list no longer shows, once the date has changed: they stay
 * visible until they are unticked, for a save links every ticked item.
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
