import { renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { usePatientList } from "./usePatientList";

vi.mock("../gateway", () => ({
  deletePatient: vi.fn(),
}));

import { deletePatient } from "../gateway";

const mockDelete = vi.mocked(deletePatient);

describe("usePatientList", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({ patients: [], patientsLoading: false, funds: [] });
  });

  it("ticket #1062: a call that throws gives a translated message, not its own text", async () => {
    mockDelete.mockRejectedValue(new Error("ipc down"));

    const { result } = renderHook(() => usePatientList());

    await expect(result.current.deletePatient("p1")).rejects.toThrow(
      "An unexpected error occurred.",
    );
  });

  it("a refusal keeps its own translated reason", async () => {
    mockDelete.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });

    const { result } = renderHook(() => usePatientList());

    await expect(result.current.deletePatient("p1")).rejects.toThrow(/database error/i);
  });
});
