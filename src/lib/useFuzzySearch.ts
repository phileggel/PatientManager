import Fuse from "fuse.js";
import { useMemo } from "react";

interface FuzzySearchOptions<T> {
  /** Fuse match-score threshold (0 = exact, 1 = anything). Defaults to 0.3. */
  threshold?: number;
  /**
   * Optional opt-in: items where `item[priorityKey]` is truthy bubble up
   * above falsy ones, after an exact match, via a stable sort, preserving Fuse's
   * intra-bucket match-score order.
   */
  priorityKey?: keyof T;
}

/**
 * Generic hook to handle fuzzy search logic using Fuse.js.
 *
 * An item one of whose keys is the text typed, whatever its case, comes first (#1169).
 */
export function useFuzzySearch<T>(
  query: string,
  list: T[],
  keys: string[],
  options: FuzzySearchOptions<T> = {},
) {
  const { threshold = 0.3, priorityKey } = options;

  const fuse = useMemo(() => {
    return new Fuse(list, {
      keys,
      threshold,
      distance: 100,
    });
  }, [list, keys, threshold]);

  return useMemo(() => {
    // We only start searching after 2 characters for better performance
    if (query.length < 2) {
      return [];
    }

    const typed = query.trim().toLowerCase();
    const isExact = (item: T) =>
      keys.some((key) => String(item[key as keyof T] ?? "").toLowerCase() === typed);
    const rank = (item: T) =>
      2 * Number(isExact(item)) + Number(!!priorityKey && !!item[priorityKey]);

    return fuse
      .search(query)
      .map((result) => result.item)
      .sort((a, b) => rank(b) - rank(a));
  }, [query, fuse, keys, priorityKey]);
}
