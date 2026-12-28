import { act, renderHook } from "@testing-library/react";
import type { FormEvent } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Fund, ProcedureType } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makePatient } from "@/tests/patient.factory";
import { useProcedureFormModal } from "./useProcedureFormModal";

vi.mock("@/features/procedure/api/gateway", () => ({
  updateProcedure: vi.fn(),
}));

// --- Test data ---

const mockProcedureTypes: ProcedureType[] = [
  { id: "pt1", name: "Consultation", default_amount: 25000, category: null },
  { id: "pt2", name: "Radio", default_amount: 50000, category: null },
];

const mockFunds: Fund[] = [
  { id: "f1", fund_identifier: "CPAM", name: "CPAM France", temp_id: null },
];

const mockPatientFull = makePatient({
  id: "p1",
  latest_procedure_type: "pt2",
  latest_fund: "f1",
  latest_date: "2026-01-15",
  latest_procedure_amount: 42500,
});

const mockPatientEmpty = makePatient({ id: "p2" });

const makeHook = (
  overrides: Parameters<typeof useProcedureFormModal>[0] = { mode: "edit", onClose: vi.fn() },
) => renderHook(() => useProcedureFormModal(overrides));

// --- Setup ---

beforeEach(() => {
  useCacheStore.setState({
    patients: [mockPatientFull, mockPatientEmpty],
    funds: mockFunds,
    procedureTypes: mockProcedureTypes,
  });
  vi.clearAllMocks();
});

// --- Patient combobox items: SSN priority ---

describe("patientItems — hasSsn flag", () => {
  it("sets hasSsn=true for patients with a non-empty ssn and false otherwise", () => {
    const withSsn = { ...makePatient(), id: "p-ssn", ssn: "1234567890123" };
    const withoutSsn = { ...makePatient(), id: "p-no-ssn", ssn: null };
    const emptyStringSsn = { ...makePatient(), id: "p-empty", ssn: "" };
    useCacheStore.setState({
      patients: [withSsn, withoutSsn, emptyStringSsn],
      funds: mockFunds,
      procedureTypes: mockProcedureTypes,
    });

    const { result } = makeHook();

    const items = result.current.patientItems;
    expect(items.find((i) => i.id === "p-ssn")?.hasSsn).toBe(true);
    expect(items.find((i) => i.id === "p-no-ssn")?.hasSsn).toBe(false);
    expect(items.find((i) => i.id === "p-empty")?.hasSsn).toBe(false);
  });
});

// --- View mode + Edit mode: error handling on gateway failure ---

describe("view mode — error handling", () => {
  it("shows error toast and clears loading when updateProcedure fails", async () => {
    const { toastService } = await import("@/ui/components/snackbar");
    const { updateProcedure } = await import("@/features/procedure/api/gateway");
    vi.mocked(updateProcedure).mockResolvedValueOnce({
      success: false,
      error: { code: "ProcedureNotFound", procedure_id: "proc-1" },
    });

    const procedure = {
      id: "proc-view",
      patient_id: "p1",
      fund_id: "f1",
      procedure_type_id: "pt2",
      procedure_date: "2026-02-10",
      billed_amount: 50000,
      payment_method: "CASH" as const,
      fund_reconciliation_date: "",

      confirmed_payment_date: "2026-02-15",
      payment_status: "RECONCILED" as const,
      written_off_on: null,
      paid_amount: 50000,
    };

    const { result } = makeHook({ mode: "view", procedure, onClose: vi.fn() });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as FormEvent);
    });

    expect(toastService.show).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.loading).toBe(false);
  });
});

describe("edit mode — error handling", () => {
  it("shows error toast and clears loading when updateProcedure fails", async () => {
    const { toastService } = await import("@/ui/components/snackbar");
    const { updateProcedure } = await import("@/features/procedure/api/gateway");
    vi.mocked(updateProcedure).mockResolvedValueOnce({
      success: false,
      error: { code: "ProcedureNotFound", procedure_id: "proc-1" },
    });

    const procedure = {
      id: "proc-edit",
      patient_id: "p1",
      fund_id: "f1",
      procedure_type_id: "pt2",
      procedure_date: "2026-02-10",
      billed_amount: 50000,
      payment_method: "NONE" as const,
      fund_reconciliation_date: "",

      confirmed_payment_date: "",
      payment_status: "CREATED" as const,
      written_off_on: null,
      paid_amount: null,
    };

    const { result } = makeHook({ mode: "edit", procedure, onClose: vi.fn() });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as FormEvent);
    });

    expect(toastService.show).toHaveBeenCalledWith("error", expect.any(String));
    expect(result.current.loading).toBe(false);
  });
});

// --- Edit mode ---

describe("edit mode — initializes from procedure", () => {
  it("pre-fills form fields from the provided procedure", () => {
    const procedure = {
      id: "proc-edit",
      patient_id: "p1",
      fund_id: "f1",
      procedure_type_id: "pt2",
      procedure_date: "2026-02-10",
      billed_amount: 50000,
      payment_method: "CASH" as const,
      fund_reconciliation_date: "",

      confirmed_payment_date: "2026-02-15",
      payment_status: "CREATED" as const,
      written_off_on: null,
      paid_amount: 50000,
    };

    const { result } = makeHook({ mode: "edit", procedure, onClose: vi.fn() });

    expect(result.current.patientId).toBe("p1");
    expect(result.current.fundId).toBe("f1");
    expect(result.current.procedureTypeId).toBe("pt2");
    expect(result.current.procedureDate).toBe("2026-02-10");
    expect(result.current.billedAmount).toBe(50);
  });
});

describe("view mode — calls updateProcedure with only procedure_type_id changed", () => {
  it("passes through all original fields except procedure_type_id", async () => {
    const { updateProcedure } = await import("@/features/procedure/api/gateway");
    vi.mocked(updateProcedure).mockResolvedValueOnce({
      success: true,
      data: {
        outcome: "Updated",
        procedure: {
          id: "proc-view",
          patient_id: "p1",
          fund_id: "f1",
          procedure_type_id: "pt1",
          procedure_date: "2026-02-10",
          billed_amount: 50000,
          payment_method: "CASH",
          fund_reconciliation_date: "",

          confirmed_payment_date: "2026-02-15",
          payment_status: "RECONCILED",
          written_off_on: null,
          paid_amount: 50000,
        },
      },
    });

    const procedure = {
      id: "proc-view",
      patient_id: "p1",
      fund_id: "f1",
      procedure_type_id: "pt2",
      procedure_date: "2026-02-10",
      billed_amount: 50000,
      payment_method: "CASH" as const,
      fund_reconciliation_date: "",

      confirmed_payment_date: "2026-02-15",
      payment_status: "RECONCILED" as const,
      written_off_on: null,
      paid_amount: 50000,
    };

    const { result } = makeHook({ mode: "view", procedure, onClose: vi.fn() });

    act(() => {
      result.current.handleProcedureTypeChange("pt1");
    });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as FormEvent);
    });

    expect(updateProcedure).toHaveBeenCalledWith({
      id: "proc-view",
      patient_id: "p1",
      fund_id: "f1",
      procedure_type_id: "pt1",
      procedure_date: "2026-02-10",
      billed_amount: 50000,
      payment_method: "CASH",
      // Empty-string dates on the procedure are sent as null over the wire.
      fund_reconciliation_date: null,
      confirmed_payment_date: "2026-02-15",
      paid_amount: 50000,
      payment_status: "RECONCILED",
    });
  });
});

describe("view mode — confirmed_payment_date empty string is sent as null", () => {
  it("converts empty confirmed_payment_date to null in view mode", async () => {
    const { updateProcedure } = await import("@/features/procedure/api/gateway");
    vi.mocked(updateProcedure).mockResolvedValueOnce({
      success: true,
      data: {
        outcome: "Updated",
        procedure: {
          id: "proc-view-nodate",
          patient_id: "p1",
          fund_id: null,
          procedure_type_id: "pt1",
          procedure_date: "2026-02-10",
          billed_amount: 50000,
          payment_method: "NONE",
          fund_reconciliation_date: "",

          confirmed_payment_date: "",
          payment_status: "CREATED",
          written_off_on: null,
          paid_amount: null,
        },
      },
    });

    const procedure = {
      id: "proc-view-nodate",
      patient_id: "p1",
      fund_id: null,
      procedure_type_id: "pt2",
      procedure_date: "2026-02-10",
      billed_amount: 50000,
      payment_method: "NONE" as const,
      fund_reconciliation_date: "",

      confirmed_payment_date: "",
      payment_status: "CREATED" as const,
      written_off_on: null,
      paid_amount: null,
    };

    const { result } = makeHook({ mode: "view", procedure, onClose: vi.fn() });

    act(() => {
      result.current.handleProcedureTypeChange("pt1");
    });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as FormEvent);
    });

    expect(updateProcedure).toHaveBeenCalledWith(
      expect.objectContaining({
        fund_reconciliation_date: null,
        confirmed_payment_date: null,
      }),
    );
  });
});

describe("patientItems — formatted with INS for ComboboxField", () => {
  it("includes name and SSN in parentheses for each patient", () => {
    const { result } = makeHook({ mode: "edit", onClose: vi.fn() });
    // Both mock patients use the factory default SSN "1234567890123" and name "Marie Dupont"
    const item = result.current.patientItems.find((i) => i.id === mockPatientFull.id);
    expect(item?.label).toBe("Marie Dupont (1234567890123)");
  });

  it("all patients from store are represented with id and label", () => {
    const { result } = makeHook({ mode: "edit", onClose: vi.fn() });
    expect(result.current.patientItems).toHaveLength(2);
    expect(result.current.patientItems.every((i) => i.id && i.label)).toBe(true);
  });
});

describe("edit mode — calls updateProcedure on submit", () => {
  it("calls updateProcedure with correct fields", async () => {
    const { updateProcedure } = await import("@/features/procedure/api/gateway");
    vi.mocked(updateProcedure).mockResolvedValueOnce({
      success: true,
      data: {
        outcome: "Updated",
        procedure: {
          id: "proc-edit",
          patient_id: "p1",
          fund_id: "f1",
          procedure_type_id: "pt1",
          procedure_date: "2026-02-10",
          billed_amount: 25000,
          payment_method: "NONE",
          fund_reconciliation_date: "",

          confirmed_payment_date: "",
          payment_status: "CREATED",
          written_off_on: null,
          paid_amount: null,
        },
      },
    });

    const procedure = {
      id: "proc-edit",
      patient_id: "p1",
      fund_id: "f1",
      procedure_type_id: "pt2",
      procedure_date: "2026-02-10",
      billed_amount: 50000,
      payment_method: "NONE" as const,
      fund_reconciliation_date: "",

      confirmed_payment_date: "",
      payment_status: "CREATED" as const,
      written_off_on: null,
      paid_amount: null,
    };

    const { result } = makeHook({ mode: "edit", procedure, onClose: vi.fn() });

    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as FormEvent);
    });

    expect(updateProcedure).toHaveBeenCalledWith(
      expect.objectContaining({
        id: "proc-edit",
        patient_id: "p1",
        fund_id: "f1",
        procedure_type_id: "pt2",
        procedure_date: "2026-02-10",
        billed_amount: 50000,
        // Payment fields passed through unchanged from original procedure (PRO-050).
        // Empty-string dates on the procedure are sent as null over the wire.
        payment_method: "NONE",
        fund_reconciliation_date: null,
        confirmed_payment_date: null,
        paid_amount: null,
        payment_status: "CREATED",
      }),
    );
  });
});

describe("PRO-255 — an edit that changes nothing", () => {
  const submit = (result: { current: ReturnType<typeof useProcedureFormModal> }) =>
    act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as FormEvent);
    });

  it("PRO-255: an edit answered unchanged closes the dialog without a message", async () => {
    const { toastService } = await import("@/ui/components/snackbar");
    const { updateProcedure } = await import("@/features/procedure/api/gateway");
    vi.mocked(updateProcedure).mockResolvedValueOnce({
      success: true,
      data: { outcome: "Unchanged" },
    });
    const onClose = vi.fn();
    const onSuccess = vi.fn();
    const procedure = {
      id: "proc-1",
      patient_id: "p1",
      fund_id: "f1",
      procedure_type_id: "pt1",
      procedure_date: "2026-02-10",
      billed_amount: 50000,
      payment_method: "NONE",
      payment_status: "CREATED",
      written_off_on: null,
      fund_reconciliation_date: "",
      confirmed_payment_date: "",
      paid_amount: null,
    } as const;
    const { result } = makeHook({ mode: "edit", procedure, onClose, onSuccess });

    await submit(result);

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onSuccess).not.toHaveBeenCalled();
    expect(toastService.show).not.toHaveBeenCalled();
  });
});
