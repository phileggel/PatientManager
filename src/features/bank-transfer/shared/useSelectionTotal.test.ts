import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BankManualMatchError } from "@/bindings";
import type { ServiceResult } from "@/types/api";

vi.mock("../gateway", () => ({ getFundGroupsTotal: vi.fn() }));
vi.mock("../direct_payment/gateway", () => ({ getProceduresTotal: vi.fn() }));

vi.mock("@/infra/logger", () => ({
  logger: { info: vi.fn(), error: vi.fn(), debug: vi.fn(), warn: vi.fn() },
}));

import { logger } from "@/infra/logger";
import * as directGateway from "../direct_payment/gateway";
import * as gateway from "../gateway";
import { type SelectionKind, useSelectionTotal } from "./useSelectionTotal";

type Total = ServiceResult<number, BankManualMatchError>;
const groupsTotal = vi.mocked(gateway.getFundGroupsTotal);
const proceduresTotal = vi.mocked(directGateway.getProceduresTotal);

const render = (kind: SelectionKind, ids: string[]) =>
  renderHook(({ kind, ids }) => useSelectionTotal(kind, ids), { initialProps: { kind, ids } });

describe("useSelectionTotal (BSM-072)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("is 0 for an empty selection, and asks nothing", () => {
    const { result } = render("groups", []);

    expect(result.current).toBe(0);
    expect(groupsTotal).not.toHaveBeenCalled();
  });

  it("reads the groups' total, or the procedures', from the backend", async () => {
    groupsTotal.mockResolvedValue({ success: true, data: 50_000 });
    proceduresTotal.mockResolvedValue({ success: true, data: 30_000 });
    const { result, rerender } = render("groups", ["g-1"]);

    await waitFor(() => expect(result.current).toBe(50_000));
    expect(groupsTotal).toHaveBeenCalledWith(["g-1"]);

    rerender({ kind: "procedures", ids: ["p-1"] });
    await waitFor(() => expect(result.current).toBe(30_000));
    expect(proceduresTotal).toHaveBeenCalledWith(["p-1"]);
  });

  it("knows no total before the first answer, then keeps the last while the next comes", async () => {
    let answerSecond: (total: Total) => void = () => {};
    groupsTotal
      .mockResolvedValueOnce({ success: true, data: 50_000 })
      .mockImplementationOnce(() => new Promise<Total>((resolve) => (answerSecond = resolve)));
    const { result, rerender } = render("groups", ["g-1"]);

    expect(result.current).toBeNull();
    await waitFor(() => expect(result.current).toBe(50_000));

    rerender({ kind: "groups", ids: ["g-1", "g-2"] });
    expect(result.current).toBe(50_000);
    answerSecond({ success: true, data: 80_000 });
    await waitFor(() => expect(result.current).toBe(80_000));
  });

  it("asks once for the same ids in a new array", async () => {
    groupsTotal.mockResolvedValue({ success: true, data: 50_000 });
    const { result, rerender } = render("groups", ["g-1"]);
    await waitFor(() => expect(result.current).toBe(50_000));

    rerender({ kind: "groups", ids: ["g-1"] });

    expect(groupsTotal).toHaveBeenCalledTimes(1);
  });

  it("drops an answer for a selection no longer held", async () => {
    let answerFirst: (total: Total) => void = () => {};
    groupsTotal
      .mockImplementationOnce(() => new Promise<Total>((resolve) => (answerFirst = resolve)))
      .mockResolvedValueOnce({ success: true, data: 80_000 });
    const { result, rerender } = render("groups", ["g-1"]);

    rerender({ kind: "groups", ids: ["g-1", "g-2"] });
    await waitFor(() => expect(result.current).toBe(80_000));
    answerFirst({ success: true, data: 50_000 });

    await Promise.resolve();
    expect(result.current).toBe(80_000);
  });

  it("knows no total once the backend refuses, and logs the code", async () => {
    groupsTotal
      .mockResolvedValueOnce({ success: true, data: 50_000 })
      .mockResolvedValueOnce({ success: false, error: { code: "DatabaseError" } });
    const { result, rerender } = render("groups", ["g-1"]);
    await waitFor(() => expect(result.current).toBe(50_000));

    rerender({ kind: "groups", ids: ["g-1", "g-2"] });

    await waitFor(() => expect(result.current).toBeNull());
    expect(logger.error).toHaveBeenCalled();
  });

  it("knows no total once the read itself fails, and logs it", async () => {
    groupsTotal
      .mockResolvedValueOnce({ success: true, data: 50_000 })
      .mockRejectedValueOnce(new Error("no answer"));
    const { result, rerender } = render("groups", ["g-1"]);
    await waitFor(() => expect(result.current).toBe(50_000));

    rerender({ kind: "groups", ids: ["g-1", "g-2"] });

    await waitFor(() => expect(result.current).toBeNull());
    expect(logger.error).toHaveBeenCalled();
  });

  it("is 0 again once the selection is emptied", async () => {
    groupsTotal.mockResolvedValue({ success: true, data: 50_000 });
    const { result, rerender } = render("groups", ["g-1"]);
    await waitFor(() => expect(result.current).toBe(50_000));

    rerender({ kind: "groups", ids: [] });

    expect(result.current).toBe(0);
  });
});
