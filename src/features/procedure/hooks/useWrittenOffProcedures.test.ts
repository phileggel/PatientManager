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

  it("PRO-344a: reads the written-off procedures while the switch is on, again on a change", async () => {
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

  it("reads nothing while the switch is off", () => {
    const { result } = renderHook(() => useWrittenOffProcedures(false, 0));

    expect(getWrittenOffProcedures).not.toHaveBeenCalled();
    expect(result.current.writtenOff).toEqual([]);
  });
});
