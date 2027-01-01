import { act, render, renderHook, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { reportProblem } from "../error";
import { Dialog } from "../modal/Dialog";
import { NativeDialog } from "../modal/NativeDialog";
import { SnackbarLayer } from "./SnackbarLayer";
import { toastService } from "./toastService";
import { type Snackbar, useSnackbar } from "./useSnackbar";

// The real service: the test setup replaces it everywhere else.
vi.unmock("@/ui/components/snackbar/toastService");

const FAILED: Snackbar = { id: "1", type: "error", message: "Not saved." };
const DONE: Snackbar = { id: "2", type: "success", message: "Saved." };

const windowNamed = (id: string) => (
  <NativeDialog key={id} id={id} onClose={vi.fn()} className="w-64">
    <p>{id}</p>
  </NativeDialog>
);

describe("SnackbarLayer (#349)", () => {
  it("shows a message in the window on top, and back in the page once none is open", () => {
    const layer = <SnackbarLayer key="layer" snackbars={[FAILED]} onDismiss={vi.fn()} />;
    const { rerender } = render(<>{[layer]}</>);
    const holder = () => screen.getByText("Not saved.").closest("dialog")?.id;
    expect(holder()).toBeUndefined();

    rerender(<>{[layer, windowNamed("first")]}</>);
    expect(holder()).toBe("first");
    rerender(<>{[layer, windowNamed("first"), windowNamed("second")]}</>);
    expect(holder()).toBe("second");
    rerender(<>{[layer, windowNamed("first")]}</>);
    expect(holder()).toBe("first");
    rerender(<>{[layer]}</>);
    expect(holder()).toBeUndefined();
    expect(screen.getByText("Not saved.")).toBeInTheDocument();
  });

  it("offers the report on an error only, and dismisses the message once it is asked for", async () => {
    const opened = vi.fn();
    const unsubscribe = reportProblem.subscribe(opened);
    const onDismiss = vi.fn();
    render(<SnackbarLayer snackbars={[FAILED, DONE]} onDismiss={onDismiss} />);

    await userEvent.click(screen.getByRole("button", { name: "Report" }));

    expect(opened).toHaveBeenCalledTimes(1);
    expect(onDismiss).toHaveBeenCalledWith("1");
    unsubscribe();
  });
});

function Host() {
  const { snackbars, dismissSnackbar } = useSnackbar();
  return <SnackbarLayer snackbars={snackbars} onDismiss={dismissSnackbar} />;
}

describe("a message in a window (#1273)", () => {
  const layer = <Host key="host" />;
  const form = (
    <Dialog
      key="form"
      id="form"
      isOpen
      onClose={vi.fn()}
      title="A form"
      actions={<button type="button">Save</button>}
    >
      <p>the fields</p>
    </Dialog>
  );

  it("is above the buttons of the window, which it pushes down", () => {
    render(<>{[layer, form]}</>);

    act(() => toastService.show("error", "Not saved."));

    const message = screen.getByText("Not saved.");
    const follows = (one: HTMLElement, other: HTMLElement) =>
      Boolean(one.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_FOLLOWING);
    expect(follows(screen.getByText("the fields"), message)).toBe(true);
    expect(follows(message, screen.getByRole("button", { name: "Save" }))).toBe(true);
  });

  it("goes with the window when it is an error, and stays on the page when it is not", () => {
    const { rerender } = render(<>{[layer, form]}</>);
    act(() => toastService.show("error", "Not saved."));
    act(() => toastService.show("success", "Saved."));

    rerender(<>{[layer]}</>);

    expect(screen.queryByText("Not saved.")).not.toBeInTheDocument();
    expect(screen.getByText("Saved.")).toBeInTheDocument();
  });

  it("stays when another window closes over it", () => {
    const { rerender } = render(<>{[layer, form]}</>);
    act(() => toastService.show("error", "Not saved."));

    rerender(<>{[layer, form, windowNamed("help")]}</>);
    rerender(<>{[layer, form]}</>);

    expect(screen.getByText("Not saved.").closest("dialog")?.id).toBe("form");
  });

  it("stays on the page when it came as the window closed", () => {
    const { rerender } = render(<>{[layer, form]}</>);

    act(() => {
      toastService.show("error", "Not saved.");
      rerender(<>{[layer]}</>);
    });

    expect(screen.getByText("Not saved.")).toBeInTheDocument();
  });
});

describe("a message that offers something (#1242)", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  const show = (onClick: () => void) =>
    act(() => toastService.show("success", "Added elsewhere.", { label: "Show it", onClick }));

  it("does it on a click, and goes", async () => {
    const onClick = vi.fn();
    render(<Host />);
    show(onClick);

    await userEvent.click(screen.getByRole("button", { name: "Show it" }));

    expect(onClick).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Added elsewhere.")).not.toBeInTheDocument();
  });

  it("goes when nothing is left to act on", () => {
    const page = new AbortController();
    render(<Host />);
    act(() =>
      toastService.show("success", "Added elsewhere.", {
        label: "Show it",
        onClick: vi.fn(),
        signal: page.signal,
      }),
    );
    expect(screen.getByText("Added elsewhere.")).toBeInTheDocument();

    act(() => page.abort());

    expect(screen.queryByText("Added elsewhere.")).not.toBeInTheDocument();
  });

  it("offers nothing when what it acts on is gone before it shows", () => {
    const page = new AbortController();
    page.abort();
    render(<Host />);

    act(() =>
      toastService.show("success", "Added elsewhere.", {
        label: "Show it",
        onClick: vi.fn(),
        signal: page.signal,
      }),
    );

    expect(screen.getByText("Added elsewhere.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Show it" })).not.toBeInTheDocument();
  });

  it("stays as long as an error: it takes a click", () => {
    vi.useFakeTimers();
    render(<Host />);
    show(vi.fn());

    act(() => void vi.advanceTimersByTime(9_900));
    expect(screen.getByText("Added elsewhere.")).toBeInTheDocument();
    act(() => void vi.advanceTimersByTime(200));
    expect(screen.queryByText("Added elsewhere.")).not.toBeInTheDocument();
  });
});

describe("a window that closes as it shows a message (#1238)", () => {
  const page = (snackbars: Snackbar[], windows: string[]) => (
    <>
      <p>the page</p>
      <SnackbarLayer snackbars={snackbars} onDismiss={vi.fn()} />
      {windows.map(windowNamed)}
    </>
  );

  it("leaves the page there, with its message", () => {
    const { rerender } = render(page([], ["form"]));

    rerender(page([DONE], []));

    expect(screen.getByText("the page")).toBeInTheDocument();
    expect(screen.getByText("Saved.").closest("dialog")).toBeNull();
  });

  it("shows its message in the window behind it", () => {
    const { rerender } = render(page([], ["list", "form"]));

    rerender(page([DONE], ["list"]));

    expect(screen.getByText("Saved.").closest("dialog")?.id).toBe("list");
  });
});

describe("useSnackbar (#349)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it.each([
    ["error", 10_000],
    ["success", 5000],
  ] as const)("keeps a message of type %s for %i ms", (type, stay) => {
    const { result } = renderHook(() => useSnackbar());
    act(() => toastService.show(type, "A message"));

    act(() => vi.advanceTimersByTime(stay - 1));
    expect(result.current.snackbars).toHaveLength(1);
    act(() => vi.advanceTimersByTime(1));
    expect(result.current.snackbars).toHaveLength(0);
  });
});
