import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useBackendRead } from "./useBackendRead";

const onAnswer = vi.fn();

/** A read whose answers are given by hand, in any order. */
function heldRead() {
  const answers: ((value: string) => void)[] = [];
  const read = vi.fn(() => new Promise<string>((resolve) => answers.push(resolve)));
  return { read, answer: (call: number, value: string) => act(async () => answers[call]?.(value)) };
}

const raise = (event: string) => act(async () => window.dispatchEvent(new Event(event)));

describe("useBackendRead (FE-12)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("reads once, then again on its event, and says which is a refresh", async () => {
    const read = vi.fn().mockResolvedValueOnce("first").mockResolvedValueOnce("second");
    renderHook(() => useBackendRead(read, "procedure_updated", onAnswer));
    await waitFor(() => expect(onAnswer).toHaveBeenLastCalledWith("first", false));

    await raise("banktransfer_updated");
    expect(read).toHaveBeenCalledTimes(1);

    await raise("procedure_updated");
    expect(onAnswer).toHaveBeenLastCalledWith("second", true);
  });

  it("reads again when what it reads changes", async () => {
    const { rerender } = renderHook(
      ({ read }) => useBackendRead(read, "procedure_updated", onAnswer),
      { initialProps: { read: async () => "of a" } },
    );
    await waitFor(() => expect(onAnswer).toHaveBeenLastCalledWith("of a", false));

    rerender({ read: async () => "of b" });

    await waitFor(() => expect(onAnswer).toHaveBeenLastCalledWith("of b", false));
  });

  it("ignores an answer that a later read has overtaken", async () => {
    const { read, answer } = heldRead();
    renderHook(() => useBackendRead(read, "procedure_updated", onAnswer));
    await raise("procedure_updated");

    await answer(1, "new");
    await answer(0, "old");

    expect(onAnswer.mock.calls).toEqual([["new", false]]);
  });

  it("ignores an answer that arrives once it is gone, and listens no more", async () => {
    const { read, answer } = heldRead();
    const { unmount } = renderHook(() => useBackendRead(read, "procedure_updated", onAnswer));

    unmount();
    await answer(0, "late");
    await raise("procedure_updated");

    expect(onAnswer).not.toHaveBeenCalled();
    expect(read).toHaveBeenCalledTimes(1);
  });
});
