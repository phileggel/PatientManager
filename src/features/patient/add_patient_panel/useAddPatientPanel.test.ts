import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { makePatient } from "@/tests/patient.factory";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import { useAddPatientPanel } from "./useAddPatientPanel";

vi.mock("../gateway", () => ({
  addPatient: vi.fn(),
}));

import { addPatient } from "../gateway";

const mockAdd = vi.mocked(addPatient);
const mockToast = vi.mocked(toastService.show);

describe("useAddPatientPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it.each(["NameEmpty", "NonAnonymousRequiresName"] as const)(
    "shows %s under the name field, without a toast",
    async (code) => {
      mockAdd.mockResolvedValue({ success: false, error: { code } });
      const { result } = renderHook(() => useAddPatientPanel());

      await act(async () => {
        await result.current.handleSubmit({
          preventDefault: vi.fn(),
        } as unknown as React.FormEvent);
      });

      expect(result.current.errors.name).toBeTruthy();
      expect(mockToast).not.toHaveBeenCalled();
    },
  );

  it("PAT-015: says under the SSN field who holds the SSN, and keeps what was typed", async () => {
    useCacheStore.setState({ patients: [makePatient({ id: "p-claire" })] });
    mockAdd.mockResolvedValue({
      success: false,
      error: { code: "SsnAlreadyUsed", patient_id: "p-claire" },
    });
    const { result } = renderHook(() => useAddPatientPanel());
    act(() => {
      result.current.handleChange({
        target: { name: "ssn", value: "2000000000001" },
      } as React.ChangeEvent<HTMLInputElement>);
    });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(result.current.errors).toEqual({ ssn: "SSN already used by Marie Dupont" });
    expect(result.current.formData.ssn).toBe("2000000000001");
    expect(mockToast).not.toHaveBeenCalled();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("PAT-S7: a wrong SSN is said in a toast", async () => {
    mockAdd.mockResolvedValue({ success: false, error: { code: "InvalidSsn" } });
    const { result } = renderHook(() => useAddPatientPanel());

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(mockToast).toHaveBeenCalledWith(
      "error",
      expect.stringContaining("SSN must be 13 numeric digits"),
    );
    expect(result.current.errors).toEqual({});
  });

  it("sends what was typed as it is: reading it is the backend's", async () => {
    mockAdd.mockResolvedValue({ success: true, data: makePatient() });
    const { result } = renderHook(() => useAddPatientPanel());

    act(() => {
      result.current.handleChange({
        target: { name: "name", value: "  Test Patient " },
      } as React.ChangeEvent<HTMLInputElement>);
    });
    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(mockAdd).toHaveBeenCalledWith("  Test Patient ", "", false);
  });

  it("handleChange clears the error for the edited field", async () => {
    mockAdd.mockResolvedValue({ success: false, error: { code: "NameEmpty" } });
    const { result } = renderHook(() => useAddPatientPanel());

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });
    expect(result.current.errors.name).toBeTruthy();

    act(() => {
      result.current.handleChange({
        target: { name: "name", value: "A" },
      } as React.ChangeEvent<HTMLInputElement>);
    });

    expect(result.current.errors.name).toBeUndefined();
  });

  it("resets form and shows success toast when gateway returns success", async () => {
    mockAdd.mockResolvedValue({ success: true, data: { ...makePatient(), name: "Test" } });

    const { result } = renderHook(() => useAddPatientPanel());

    act(() => {
      result.current.handleChange({
        target: { name: "name", value: "Test Patient" },
      } as React.ChangeEvent<HTMLInputElement>);
    });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(result.current.formData.name).toBe("");
    expect(mockToast).toHaveBeenCalledWith("success", expect.any(String));
  });

  it("shows error toast and keeps form when gateway returns failure", async () => {
    mockAdd.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });

    const { result } = renderHook(() => useAddPatientPanel());

    act(() => {
      result.current.handleChange({
        target: { name: "name", value: "Test Patient" },
      } as React.ChangeEvent<HTMLInputElement>);
    });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(result.current.formData.name).toBe("Test Patient");
    expect(mockToast).toHaveBeenCalledWith("error", expect.any(String));
  });

  it("shows error toast and resets loading when gateway throws an exception", async () => {
    mockAdd.mockRejectedValue(new Error("network error"));

    const { result } = renderHook(() => useAddPatientPanel());

    act(() => {
      result.current.handleChange({
        target: { name: "name", value: "Test Patient" },
      } as React.ChangeEvent<HTMLInputElement>);
    });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });

    expect(mockToast).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.loading).toBe(false);
  });
});
