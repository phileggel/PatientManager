import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ServiceResult } from "@/types/api";

vi.mock("@/infra/logger", () => ({ logger: { error: vi.fn() } }));

import { useSelectionRead } from "./useSelectionRead";

type Answer = ServiceResult<number, { code: string }>;
const read = vi.fn<(ids: string[]) => Promise<Answer>>();
const render = () =>
  renderHook(({ ids }) => useSelectionRead(ids, read), { initialProps: { ids: ["a"] } });

describe("useSelectionRead", () => {
  beforeEach(() => {
    vi.resetAllMocks();
  });

  it("keeps the last answer, told as no longer current, while the next one comes", async () => {
    let answer: (next: Answer) => void = () => {};
    read
      .mockResolvedValueOnce({ success: true, data: 1 })
      .mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
    const { result, rerender } = render();
    await waitFor(() => expect(result.current).toEqual({ data: 1, error: null, isCurrent: true }));

    rerender({ ids: ["a", "b"] });
    expect(result.current).toEqual({ data: 1, error: null, isCurrent: false });

    answer({ success: true, data: 2 });
    await waitFor(() => expect(result.current).toEqual({ data: 2, error: null, isCurrent: true }));
  });

  it("drops the late answer of a selection no longer held", async () => {
    let answerFirst: (late: Answer) => void = () => {};
    read
      .mockReturnValueOnce(
        new Promise((resolve) => {
          answerFirst = resolve;
        }),
      )
      .mockResolvedValueOnce({ success: true, data: 2 });
    const { result, rerender } = render();
    rerender({ ids: ["a", "b"] });
    await waitFor(() => expect(result.current.data).toBe(2));

    await act(async () => answerFirst({ success: true, data: 1 }));
    expect(result.current).toEqual({ data: 2, error: null, isCurrent: true });
  });

  it("gives the refusal, until another selection is read", async () => {
    const error = { code: "DatabaseError" };
    read
      .mockResolvedValueOnce({ success: false, error })
      .mockResolvedValueOnce({ success: true, data: 2 });
    const { result, rerender } = render();
    await waitFor(() => expect(result.current).toEqual({ data: null, error, isCurrent: true }));

    rerender({ ids: ["b"] });
    expect(result.current.error).toBeNull();
    await waitFor(() => expect(result.current.data).toBe(2));
  });
});
