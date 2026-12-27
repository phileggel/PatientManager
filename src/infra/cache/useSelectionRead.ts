import { useEffect, useState } from "react";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types/api";

interface Answer<T, E> {
  /** The last answer known: `null` before the first one, and after a failed read. */
  data: T | null;
  /** Why the read of the selection held failed, if it did. */
  error: E | null;
  /** Whether `data` answers the selection held now: false while its read is under way. */
  isCurrent: boolean;
}

/**
 * What the backend says of a selection being made, asked again at each change of `ids` or of
 * `read` (the caller memoises it). While a new answer is on its way, the last one known stays;
 * an answer for a selection no longer held is dropped. An empty selection is not asked.
 */
export function useSelectionRead<T, E extends { code: string }>(
  ids: string[],
  read: (ids: string[]) => Promise<ServiceResult<T, E>>,
): Answer<T, E> {
  // The selection last read: a new array of the same ids is not another one.
  const [held, setHeld] = useState(ids);
  if (!sameIds(held, ids)) setHeld(ids);
  const [answer, setAnswer] = useState<{
    data: T | null;
    error: E | null;
    ids?: string[];
    read?: typeof read;
  }>({ data: null, error: null });

  useEffect(() => {
    if (held.length === 0) return;
    let current = true;
    const settle = (data: T | null, error: E | null) => {
      if (current) setAnswer({ data, error, ids: held, read });
    };
    read(held)
      .then((result) => {
        if (result.success) {
          settle(result.data, null);
          return;
        }
        logger.error("[useSelectionRead] The read failed", { code: result.error.code });
        settle(null, result.error);
      })
      .catch((error) => {
        logger.error("[useSelectionRead] The read threw", { error });
        settle(null, null);
      });
    return () => {
      current = false;
    };
  }, [held, read]);

  const isCurrent = answer.ids === held && answer.read === read;
  return { data: answer.data, error: isCurrent ? answer.error : null, isCurrent };
}

function sameIds(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}
