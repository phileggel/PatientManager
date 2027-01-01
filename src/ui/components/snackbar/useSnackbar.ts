import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { logger } from "@/infra/logger";
import { openDialogs } from "../modal/openDialogs";
import { type SnackbarAction, type SnackbarType, toastService } from "./toastService";

export interface Snackbar {
  id: string;
  type: SnackbarType;
  message: string;
  action?: SnackbarAction;
}

interface UseSnackbarReturn {
  snackbars: Snackbar[];
  dismissSnackbar: (id: string) => void;
  /** @deprecated Use toastService.show() directly instead */
  showSnackbar: (type: SnackbarType, message: string) => void;
}

const AUTO_DISMISS_TIMEOUT = 5000;
/** #349, #1242 — an error, or a message that offers something, stays longer: it takes a click. */
const CLICK_DISMISS_TIMEOUT = 10_000;

/**
 * useSnackbar - Subscribes to toastService and manages the snackbar queue.
 *
 * Mount this once at the app root (App.tsx) to render snackbars.
 * Any module can call toastService.show() to trigger a notification.
 */
export function useSnackbar(): UseSnackbarReturn {
  const [snackbars, setSnackbars] = useState<Snackbar[]>([]);

  const dismissSnackbar = useCallback((id: string) => {
    logger.debug("Dismissing snackbar", { id });
    setSnackbars((prev) => prev.filter((s) => s.id !== id));
  }, []);

  const addSnackbar = useCallback(
    (type: SnackbarType, message: string, offered?: SnackbarAction) => {
      // What it acts on may be gone before the message shows: it is then said with no button.
      const action = offered?.signal?.aborted ? undefined : offered;
      const id = `${Date.now()}-${Math.random()}`;
      logger.debug("Showing snackbar", { type, message });
      setSnackbars((prev) => [...prev, { id, type, message, action }]);
      action?.signal?.addEventListener("abort", () => dismissSnackbar(id), { once: true });
    },
    [dismissSnackbar],
  );

  // Subscribe to the singleton on mount
  useEffect(() => {
    return toastService.subscribe(addSnackbar);
  }, [addSnackbar]);

  // #1273 — an error goes with the window it shows in, known once what it came with is on
  // the screen: a window that closes as it says the error leaves it to the page.
  const windowOf = useRef(new Map<string, HTMLElement | null>());
  useLayoutEffect(() => {
    const known = windowOf.current;
    windowOf.current = new Map(
      snackbars
        .filter(({ type }) => type === "error")
        .map(({ id }) => [id, known.has(id) ? (known.get(id) ?? null) : openDialogs.top()]),
    );
  }, [snackbars]);
  useEffect(
    () =>
      openDialogs.subscribe(() => {
        for (const [id, dialog] of windowOf.current) {
          if (dialog && !openDialogs.has(dialog)) dismissSnackbar(id);
        }
      }),
    [dismissSnackbar],
  );

  // Auto-dismiss after timeout
  useEffect(() => {
    if (snackbars.length === 0) return;
    const latest = snackbars[snackbars.length - 1];
    if (!latest) return;
    const takesAClick = latest.type === "error" || latest.action !== undefined;
    const timeout = takesAClick ? CLICK_DISMISS_TIMEOUT : AUTO_DISMISS_TIMEOUT;
    const timer = setTimeout(() => dismissSnackbar(latest.id), timeout);
    return () => clearTimeout(timer);
  }, [snackbars, dismissSnackbar]);

  return { snackbars, dismissSnackbar, showSnackbar: toastService.show.bind(toastService) };
}
