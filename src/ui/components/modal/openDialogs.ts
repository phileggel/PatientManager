import { useSyncExternalStore } from "react";

/** The open windows, in the order the browser stacks them: the last one is on top. */
let dialogs: HTMLElement[] = [];
const listeners = new Set<() => void>();

function set(next: HTMLElement[]) {
  dialogs = next;
  for (const listener of listeners) listener();
}

export const openDialogs = {
  add: (dialog: HTMLElement) => set([...dialogs, dialog]),
  remove: (dialog: HTMLElement) => set(dialogs.filter((open) => open !== dialog)),
  isEmpty: () => dialogs.length === 0,
};

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The window on top of the others, `null` when none is open. */
export function useTopDialog(): HTMLElement | null {
  return useSyncExternalStore(subscribe, () => dialogs[dialogs.length - 1] ?? null);
}
