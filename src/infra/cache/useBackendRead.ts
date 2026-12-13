import { useEffect, useRef } from "react";
import { logger } from "@/infra/logger";

/** The backend's events `sync.ts` raises on the window, for what the cache does not hold. */
type WindowEvent = "procedure_updated" | "banktransfer_updated";

/**
 * A read of a view's own, outside the cache (FE-12): done now, when `read` changes (the
 * caller memoises it) and on each `event`. Only the latest read answers, and none once
 * the view is gone. `isRefresh` is true when this `read` has answered before: what it
 * gave is on screen, and stays there if the refresh fails (FE-21).
 */
export function useBackendRead<T>(
  read: () => Promise<T>,
  event: WindowEvent,
  onAnswer: (answer: T, isRefresh: boolean) => void,
) {
  const onAnswerRef = useRef(onAnswer);
  onAnswerRef.current = onAnswer;

  useEffect(() => {
    let latest = 0;
    let answered = false;

    const run = async () => {
      latest += 1;
      const mine = latest;
      try {
        const answer = await read();
        if (mine !== latest) return;
        onAnswerRef.current(answer, answered);
        answered = true;
      } catch (error) {
        logger.error("[useBackendRead] The read threw", { error });
      }
    };

    run();
    window.addEventListener(event, run);
    return () => {
      latest += 1;
      window.removeEventListener(event, run);
    };
  }, [read, event]);
}
