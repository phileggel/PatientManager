/**
 * #349 — what an error's « Signaler » action asks for: the report window, which the
 * application's root mounts. An observer, as `toastService`: an error message anywhere
 * opens it with nothing passed down the tree.
 */
type Listener = () => void;

const listeners = new Set<Listener>();

export const reportProblem = {
  open() {
    for (const listener of listeners) listener();
  },

  subscribe(listener: Listener): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
};
