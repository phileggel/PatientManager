import { createPortal } from "react-dom";
import { useMessageRoom } from "../modal/openDialogs";
import { Snackbar } from "./Snackbar";
import type { Snackbar as SnackbarData } from "./useSnackbar";

interface SnackbarLayerProps {
  snackbars: SnackbarData[];
  onDismiss: (id: string) => void;
}

/**
 * The messages at the bottom of the screen. While a window is open the browser makes
 * all that is outside it inert and paints it under: the messages then go in the room the
 * top window keeps for them, where they cover nothing (#349, #1273).
 */
export function SnackbarLayer({ snackbars, onDismiss }: SnackbarLayerProps) {
  const room = useMessageRoom();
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

  if (room) return createPortal(messages, room);
  return (
    <div className="absolute bottom-8 left-1/2 z-50 flex w-max max-w-md -translate-x-1/2 flex-col gap-3 pointer-events-none">
      {messages}
    </div>
  );
}
