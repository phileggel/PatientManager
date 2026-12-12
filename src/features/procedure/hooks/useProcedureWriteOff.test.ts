import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { makeProcedure, makeProcedureRow } from "@/tests/procedure.factory";

const mockToastShow = vi.hoisted(() => vi.fn());
vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: mockToastShow, subscribe: vi.fn(() => vi.fn()) },
}));

const writeOffProcedure = vi.fn();
const undoProcedureWriteOff = vi.fn();
vi.mock("../api/gateway", () => ({
  writeOffProcedure: (id: string) => writeOffProcedure(id),
  undoProcedureWriteOff: (id: string) => undoProcedureWriteOff(id),
}));

import { useProcedureWriteOff } from "./useProcedureWriteOff";

describe("useProcedureWriteOff (#597)", () => {
  const row = makeProcedureRow({ id: "proc-1", status: "CREATED", billedAmount: 45 });
  const onDone = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("PRO-340: a confirmed write-off is sent, announced and closed", async () => {
    writeOffProcedure.mockResolvedValue({
      success: true,
      data: makeProcedure({ id: "proc-1", written_off_on: "2026-12-12" }),
    });
    const { result } = renderHook(() => useProcedureWriteOff(onDone));

    act(() => result.current.ask(row, "write_off"));
    await act(() => result.current.confirm());

    expect(writeOffProcedure).toHaveBeenCalledWith("proc-1");
    expect(undoProcedureWriteOff).not.toHaveBeenCalled();
    expect(mockToastShow).toHaveBeenCalledWith("success", "Procedure written off");
    expect(result.current.pending).toBeNull();
    expect(onDone).toHaveBeenCalledOnce();
  });

  it("PRO-341: a confirmed undo is sent", async () => {
    undoProcedureWriteOff.mockResolvedValue({ success: true, data: makeProcedure() });
    const { result } = renderHook(() => useProcedureWriteOff(onDone));

    act(() => result.current.ask(row, "undo_write_off"));
    await act(() => result.current.confirm());

    expect(undoProcedureWriteOff).toHaveBeenCalledWith("proc-1");
    expect(mockToastShow).toHaveBeenCalledWith("success", "Write-off undone");
  });

  it("PRO-340A: a refusal is shown and the dialog stays open for a retry", async () => {
    writeOffProcedure.mockResolvedValue({
      success: false,
      error: { code: "ProcedureAwaitsNothing", procedure_id: "proc-1" },
    });
    const { result } = renderHook(() => useProcedureWriteOff(onDone));

    act(() => result.current.ask(row, "write_off"));
    await act(() => result.current.confirm());

    expect(mockToastShow).toHaveBeenCalledWith(
      "error",
      "This procedure awaits nothing: it cannot be written off",
    );
    expect(result.current.pending).toEqual({ row, action: "write_off" });
    expect(onDone).not.toHaveBeenCalled();
  });
});
