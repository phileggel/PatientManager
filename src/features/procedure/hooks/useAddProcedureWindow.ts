import { useCallback, useEffect, useState } from "react";

/**
 * Whether the window that adds a procedure is open. Ctrl+N opens it once the page is `ready`,
 * unless another window is open already (PRC-010).
 */
export function useAddProcedureWindow(ready: boolean) {
  const [isAdding, setIsAdding] = useState(false);
  const openAddModal = useCallback(() => setIsAdding(true), []);
  const closeAddModal = useCallback(() => setIsAdding(false), []);

  useEffect(() => {
    if (!ready) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey || e.key.toLowerCase() !== "n") return;
      // Always: the browser's own Ctrl+N would open a second window.
      e.preventDefault();
      if (!document.querySelector("dialog[open]")) openAddModal();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [ready, openAddModal]);

  return { isAdding, openAddModal, closeAddModal };
}
