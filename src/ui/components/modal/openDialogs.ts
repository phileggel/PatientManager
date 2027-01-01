import { useSyncExternalStore } from "react";

/** The open windows, in the order the browser stacks them: the last one is on top. */
let dialogs: HTMLElement[] = [];
/** The places the open windows keep for a message (`MessageRoom`). */
let rooms: HTMLElement[] = [];
const listeners = new Set<() => void>();

const notify = () => {
  for (const listener of listeners) listener();
};
const set = (next: HTMLElement[]) => {
  dialogs = next;
  notify();
};
const top = () => dialogs[dialogs.length - 1] ?? null;
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

export const openDialogs = {
  add: (dialog: HTMLElement) => set([...dialogs, dialog]),
  remove: (dialog: HTMLElement) => set(dialogs.filter((open) => open !== dialog)),
  has: (dialog: HTMLElement) => dialogs.includes(dialog),
  isEmpty: () => dialogs.length === 0,
  /** The window on top of the others, `null` when none is open. */
  top,
  subscribe,
};

export const messageRooms = {
  add: (room: HTMLElement) => {
    rooms = [...rooms, room];
    notify();
  },
  remove: (room: HTMLElement) => {
    rooms = rooms.filter((kept) => kept !== room);
    notify();
  },
};

const isBefore = (one: HTMLElement, other: HTMLElement) =>
  Boolean(one.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_FOLLOWING);

/** The room of the top window, the one above its buttons before the one at its foot. */
function topRoom(): HTMLElement | null {
  const dialog = top();
  const own = rooms.filter((room) => dialog && room.closest("dialog") === dialog);
  return own.reduce<HTMLElement | null>(
    (first, room) => (first && isBefore(first, room) ? first : room),
    null,
  );
}

/** Where a message shows while a window is open, `null` when none is. */
export function useMessageRoom(): HTMLElement | null {
  return useSyncExternalStore(subscribe, topRoom);
}
