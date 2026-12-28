/**
 * toastService - Module-level singleton for toast notifications.
 *
 * Observer pattern: any module (hook, service, callback) can call
 * toastService.show() without threading props through the component tree.
 * The useSnackbar hook subscribes at mount and drives rendering.
 */

import { soundService } from "@/ui/sound/soundService";

declare global {
  interface Window {
    /** `true` shows the snackbars in the E2E build, which hides them (docs/e2e-rules.md E11). */
    __e2eSnackbars?: boolean;
  }
}

/** The E2E build hides the snackbars unless a test asks; folds to `false` elsewhere. */
function snackbarsHiddenForE2e(): boolean {
  return import.meta.env.MODE === "e2e" && window.__e2eSnackbars !== true;
}

export type SnackbarType = "success" | "error" | "info" | "warning";

/** What the message offers: a button beside its text, which closes it. */
export interface SnackbarAction {
  label: string;
  onClick: () => void;
  /** Aborted when nothing is left to act on: the message goes with it. */
  signal?: AbortSignal;
}

type Listener = (type: SnackbarType, message: string, action?: SnackbarAction) => void;

const listeners = new Set<Listener>();

function tell(type: SnackbarType, message: string, action?: SnackbarAction) {
  if (snackbarsHiddenForE2e()) return;
  for (const fn of listeners) {
    fn(type, message, action);
  }
}

export const toastService = {
  /** Shows the message, with its sound: that of a success, or of a refusal (SND-010, SND-011). */
  show(type: SnackbarType, message: string, action?: SnackbarAction) {
    tell(type, message, action);
    if (type === "success") soundService.play("saved");
    if (type === "error") soundService.play("refused");
  },

  /** The message with no sound: what the application does or reads by itself (SND-012), or a
   * success whose sound depends on what follows (SND-013). */
  showSilently(type: SnackbarType, message: string, action?: SnackbarAction) {
    tell(type, message, action);
  },

  subscribe(listener: Listener): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
};
