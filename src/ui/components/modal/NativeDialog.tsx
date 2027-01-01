import { Portal } from "@headlessui/react";
import { type ReactNode, useCallback, useLayoutEffect, useRef } from "react";
import { MessageRoom } from "./MessageRoom";
import { openDialogs } from "./openDialogs";

interface NativeDialogProps {
  /** Stable id forwarded to the dialog root; F25. */
  id: string;
  onClose: () => void;
  /** Blocks Escape dismissal. */
  disableClose?: boolean;
  /** Panel styling applied to the <dialog> element itself, its background included (#693). */
  className: string;
  "aria-labelledby"?: string;
  children: ReactNode;
}

/** A field the user can fill: neither hidden, disabled nor read-only. */
const FIELD_TO_FILL =
  "input:not([type=hidden], [disabled], [readonly]), select:not([disabled]), textarea:not([disabled], [readonly])";

function show(dialog: HTMLDialogElement) {
  dialog.showModal();
  dialog.querySelector<HTMLElement>(FIELD_TO_FILL)?.focus();
}

/**
 * Shared base for all modal primitives (ADR-008): a native `<dialog>` opened
 * via `showModal()`. The browser top layer paints above every z-index and
 * stacks nested dialogs by open order, so modal layering carries no z-index
 * at all. The platform also provides the backdrop (`::backdrop`) and inertness
 * of the page behind. A click outside the panel never closes it: what was
 * typed stays (#809); Escape and the caller's own controls close it.
 *
 * Mounted ⇒ open: callers render it only while open (the legacy primitives'
 * `if (!isOpen) return null` contract), so the ref callback promotes the
 * element to the top layer on mount. The browser then focuses the first control, the
 * header's cross, which Enter would press: the first field to fill takes the focus (#1239).
 */
export function NativeDialog({
  id,
  onClose,
  disableClose = false,
  className,
  "aria-labelledby": labelledBy,
  children,
}: NativeDialogProps) {
  const dialogRef = useRef<HTMLElement | null>(null);
  const ref = useCallback((node: HTMLDialogElement | null) => {
    dialogRef.current = node;
    if (node && !node.open) show(node);
  }, []);

  // The top layer makes the page inert but does not stop it from scrolling.
  // Closing a nested dialog must not unlock scrolling while its parent dialog
  // is still open.
  useLayoutEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    openDialogs.add(dialog);
    document.body.style.overflow = "hidden";
    return () => {
      openDialogs.remove(dialog);
      if (openDialogs.isEmpty()) {
        document.body.style.overflow = "unset";
      }
    };
  }, []);

  return (
    <dialog
      id={id}
      ref={ref}
      aria-labelledby={labelledBy}
      // #693 — no background of its own: the caller's panel class paints it. A
      // base `bg-transparent` on the same element won over the caller's, and the
      // page showed through every window.
      className={`m-auto p-0 [&::backdrop]:bg-m3-scrim/50 [&::backdrop]:backdrop-blur-[2px] ${className}`}
      onCancel={(e) => {
        // #1097 — React also passes on the `cancel` of a dialog rendered inside
        // this one: Escape closes the window on top only.
        if (e.target !== e.currentTarget) return;
        // Escape — keep React state authoritative instead of letting the
        // platform close the element out from under the `isOpen` prop.
        e.preventDefault();
        if (!disableClose) {
          onClose();
        }
      }}
      onClose={(e) => {
        // #1263 — Chromium closes the element on a second Escape in a row, which `cancel`
        // cannot refuse: still mounted, the window shows again.
        if (e.target === e.currentTarget) show(e.currentTarget);
      }}
    >
      {/* #807 — a Headless UI list (a combobox's options) renders inside the
          dialog: portaled to the page body, it sits under the top layer,
          hidden and unclickable. */}
      <Portal.Group target={dialogRef}>{children}</Portal.Group>
      <MessageRoom />
    </dialog>
  );
}
