import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NativeDialog } from "./NativeDialog";

afterEach(() => {
  document.body.style.overflow = "unset";
});

const renderDialog = (props: Partial<React.ComponentProps<typeof NativeDialog>> = {}) =>
  render(
    <NativeDialog id="test-dialog" onClose={props.onClose ?? vi.fn()} className="w-64" {...props}>
      {props.children ?? <p>dialog content</p>}
    </NativeDialog>,
  );

describe("NativeDialog", () => {
  it("opens in the top layer via showModal on mount", () => {
    renderDialog();
    const dialog = screen.getByRole("dialog") as HTMLDialogElement;
    expect(dialog.tagName).toBe("DIALOG");
    expect(dialog.open).toBe(true);
  });

  it("closes on Escape (native cancel) while keeping React state authoritative", () => {
    const onClose = vi.fn();
    renderDialog({ onClose });
    const dialog = screen.getByRole("dialog") as HTMLDialogElement;
    fireEvent(dialog, new Event("cancel", { bubbles: false, cancelable: true }));
    expect(onClose).toHaveBeenCalledTimes(1);
    // preventDefault kept the element open — the caller unmounts it instead.
    expect(dialog.open).toBe(true);
  });

  it("does not close on Escape when disableClose is set", () => {
    const onClose = vi.fn();
    renderDialog({ onClose, disableClose: true });
    fireEvent(
      screen.getByRole("dialog"),
      new Event("cancel", { bubbles: false, cancelable: true }),
    );
    expect(onClose).not.toHaveBeenCalled();
  });

  // #1263 — Chromium closes it on a second Escape in a row, whatever `cancel` answered.
  it("#1263 — shows again when the browser closes it while it is still wanted", () => {
    renderDialog({ disableClose: true, children: <input aria-label="name" /> });
    const dialog = screen.getByRole<HTMLDialogElement>("dialog");
    screen.getByLabelText("name").blur();

    dialog.close();

    expect(dialog.open).toBe(true);
    expect(screen.getByLabelText("name")).toHaveFocus();
  });

  // #1097 — React hands a dialog's `cancel` to the dialogs it is rendered in.
  it("#1097 — Escape closes the window on top only, then the one behind it", () => {
    const closeOuter = vi.fn();
    const closeInner = vi.fn();
    renderDialog({
      onClose: closeOuter,
      children: (
        <NativeDialog id="inner-dialog" onClose={closeInner} className="w-64">
          <p>inner</p>
        </NativeDialog>
      ),
    });
    const pressEscapeOn = (id: string) =>
      fireEvent(
        document.getElementById(id) as HTMLElement,
        new Event("cancel", { bubbles: false, cancelable: true }),
      );

    pressEscapeOn("inner-dialog");
    expect(closeInner).toHaveBeenCalledTimes(1);
    expect(closeOuter).not.toHaveBeenCalled();

    pressEscapeOn("test-dialog");
    expect(closeInner).toHaveBeenCalledTimes(1);
    expect(closeOuter).toHaveBeenCalledTimes(1);
  });

  // #809 — a click outside never closes a window: what was typed stays (owner, 2026-12-05).
  it("#809 — stays open on a backdrop click (event targeting the dialog element itself)", () => {
    const onClose = vi.fn();
    renderDialog({ onClose });
    const dialog = screen.getByRole("dialog") as HTMLDialogElement;
    fireEvent.click(dialog);
    expect(onClose).not.toHaveBeenCalled();
    expect(dialog.open).toBe(true);
  });

  it("does not close on clicks inside the panel", () => {
    const onClose = vi.fn();
    renderDialog({ onClose });
    fireEvent.click(screen.getByText("dialog content"));
    expect(onClose).not.toHaveBeenCalled();
  });

  it("keeps the scroll lock until the last nested dialog unmounts", () => {
    const outer = renderDialog();
    const inner = render(
      <NativeDialog id="inner-dialog" onClose={vi.fn()} className="w-64">
        <p>inner</p>
      </NativeDialog>,
    );
    expect(document.body.style.overflow).toBe("hidden");

    inner.unmount();
    expect(document.body.style.overflow).toBe("hidden");

    outer.unmount();
    expect(document.body.style.overflow).toBe("unset");
  });

  // #1239 — the browser gives the focus to the first control, the header's cross.
  it("#1239 — opens in the first field to fill, where Enter closes nothing", async () => {
    const onClose = vi.fn();
    renderDialog({
      onClose,
      children: (
        <>
          <button type="button" onClick={onClose}>
            close
          </button>
          <input type="hidden" />
          <input aria-label="read only" readOnly />
          <input aria-label="disabled" disabled />
          <input aria-label="name" />
          <input aria-label="other" />
        </>
      ),
    });

    expect(screen.getByLabelText("name")).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(onClose).not.toHaveBeenCalled();
  });

  // #693 — the dialog adds no background of its own over the caller's panel class.
  it("keeps the caller's background as the only one on the dialog", () => {
    render(
      <NativeDialog
        id="panel-dialog"
        onClose={vi.fn()}
        className="bg-m3-surface-container-lowest/85"
      >
        <p>content</p>
      </NativeDialog>,
    );

    const classes = (document.getElementById("panel-dialog")?.className ?? "").split(/\s+/);
    expect(classes.filter((c) => c.startsWith("bg-"))).toEqual([
      "bg-m3-surface-container-lowest/85",
    ]);
  });
});
