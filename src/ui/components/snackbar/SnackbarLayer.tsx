import { createPortal } from "react-dom";
import { useTopDialog } from "../modal/openDialogs";
import { Snackbar } from "./Snackbar";
import type { Snackbar as SnackbarData } from "./useSnackbar";

interface SnackbarLayerProps {
  snackbars: SnackbarData[];
  onDismiss: (id: string) => void;
}

/** A window that closes as it shows a message is already out of the page: `showPopover()`
 *  throws there, which emptied the screen (#1238). The next render places the message. */
const showPopover = (node: HTMLDivElement | null) => {
  if (node?.isConnected) node.showPopover?.();
};

/**
 * The messages at the bottom of the screen. While a window is open the browser makes
 * all that is outside it inert and paints it under: the messages then go inside the
 * top window, as a popover, which nothing clips (#349).
 */
export function SnackbarLayer({ snackbars, onDismiss }: SnackbarLayerProps) {
  const dialog = useTopDialog();
  const messages = snackbars.map((snackbar) => (
    <div key={snackbar.id} className="pointer-events-auto">
      <Snackbar
        id={`snackbar-${snackbar.id}`}
        type={snackbar.type}
        message={snackbar.message}
        action={snackbar.action}
        onDismiss={() => onDismiss(snackbar.id)}
      />
    </div>
  ));
  const place =
    "bottom-8 left-1/2 -translate-x-1/2 flex w-max max-w-md flex-col gap-3 pointer-events-none";

  if (!dialog) {
    return <div className={`absolute z-50 ${place}`}>{messages}</div>;
  }
  if (messages.length === 0) return null;
  return createPortal(
    <div
      ref={showPopover}
      popover="manual"
      className={`fixed inset-auto m-0 overflow-visible border-0 bg-transparent p-0 ${place}`}
    >
      {messages}
    </div>,
    dialog,
  );
}
