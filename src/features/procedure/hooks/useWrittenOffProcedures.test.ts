import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { makeListedProcedure, makeProcedure } from "@/tests/procedure.factory";
import { useWrittenOffProcedures } from "./useWrittenOffProcedures";

const getWrittenOffProcedures = vi.fn();
vi.mock("../api/gateway", () => ({
  getWrittenOffProcedures: () => getWrittenOffProcedures(),
}));

describe("useWrittenOffProcedures (#597)", () => {
  beforeEach(() => {
    getWrittenOffProcedures.mockReset();
  });

  it("PRO-344: reads the written-off procedures while they are shown, again on a change", async () => {
    const june = makeListedProcedure(makeProcedure({ id: "june", written_off_on: "2026-12-12" }));
    getWrittenOffProcedures.mockResolvedValue({ success: true, data: [june] });

    const { result, rerender } = renderHook(
      ({ reloadKey }) => useWrittenOffProcedures(true, reloadKey),
      { initialProps: { reloadKey: 0 } },
    );
    await waitFor(() => expect(result.current.writtenOff).toEqual([june]));
    rerender({ reloadKey: 1 });

    await waitFor(() => expect(getWrittenOffProcedures).toHaveBeenCalledTimes(2));
  });

  it("reads nothing while they are not shown", () => {
    const { result } = renderHook(() => useWrittenOffProcedures(false, 0));

    expect(getWrittenOffProcedures).not.toHaveBeenCalled();
    expect(result.current.writtenOff).toEqual([]);
  });
});
