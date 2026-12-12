import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Fund, Patient, Procedure, ProcedureType, RawProcedure } from "@/bindings";

// ---------------------------------------------------------------------------
// Mocks — declared before importing the module under test
// ---------------------------------------------------------------------------

vi.mock("@/bindings", () => ({
  commands: {
    readAllProcedures: vi.fn(),
    addProcedure: vi.fn(),
    updateProcedure: vi.fn(),
    deleteProcedure: vi.fn(),
    readAllPatients: vi.fn(),
    readAllFunds: vi.fn(),
    readAllProcedureTypes: vi.fn(),
    addPatient: vi.fn(),
    addFund: vi.fn(),
    addProcedureType: vi.fn(),
    writeOffProcedure: vi.fn(),
    undoProcedureWriteOff: vi.fn(),
    getWrittenOffProcedures: vi.fn(),
  },
}));

// ---------------------------------------------------------------------------
// Imports
// ---------------------------------------------------------------------------

import { commands } from "@/bindings";
import {
  addProcedure,
  createNewFund,
  createNewPatient,
  createNewProcedureType,
  deleteProcedure,
  fetchAllFunds,
  fetchAllPatients,
  fetchAllProcedureTypes,
  getWrittenOffProcedures,
  readAllProcedures,
  undoProcedureWriteOff,
  updateProcedure,
  writeOffProcedure,
} from "./gateway";

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const SAMPLE_PROCEDURE: Procedure = {
  id: "proc-1",
  patient_id: "p-1",
  fund_id: null,
  procedure_type_id: "pt-1",
  procedure_date: "2026-05-01",
  billed_amount: 50000,
  payment_method: "NONE",
  fund_reconciliation_date: "",
  confirmed_payment_date: "",
  paid_amount: null,
  payment_status: "CREATED",
  written_off_on: null,
};

const SAMPLE_PATIENT: Patient = {
  id: "p-1",
  is_anonymous: false,
  name: "Alice",
  ssn: "1234567890123",
  latest_procedure_type: null,
  latest_fund: null,
  latest_date: "",
  latest_procedure_amount: null,
};

const SAMPLE_FUND: Fund = {
  id: "f-1",
  fund_identifier: "CPAM",
  name: "CPAM France",
  temp_id: null,
};

const SAMPLE_PROCEDURE_TYPE: ProcedureType = {
  id: "pt-1",
  name: "Consultation",
  default_amount: 25000,
  category: null,
};

const SAMPLE_RAW_PROCEDURE: RawProcedure = {
  id: "proc-1",
  patient_id: "p-1",
  fund_id: null,
  procedure_type_id: "pt-1",
  procedure_date: "2026-05-01",
  billed_amount: 50000,
  payment_method: "NONE",
  fund_reconciliation_date: null,
  confirmed_payment_date: null,
  paid_amount: null,
  payment_status: "CREATED",
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

beforeEach(() => {
  vi.clearAllMocks();
});

// ---------------------------------------------------------------------------
// readAllProcedures
// ---------------------------------------------------------------------------

describe("readAllProcedures", () => {
  it("returns success result with data on ok", async () => {
    vi.mocked(commands.readAllProcedures).mockResolvedValue({
      status: "ok",
      data: [SAMPLE_PROCEDURE],
    });
    const result = await readAllProcedures();
    expect(result).toEqual({ success: true, data: [SAMPLE_PROCEDURE] });
  });

  it("returns failure result with error on error", async () => {
    vi.mocked(commands.readAllProcedures).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const result = await readAllProcedures();
    expect(result).toEqual({ success: false, error: { code: "DatabaseError" } });
  });
});

// ---------------------------------------------------------------------------
// addProcedure
// ---------------------------------------------------------------------------

describe("addProcedure", () => {
  it("forwards args positionally and returns success", async () => {
    vi.mocked(commands.addProcedure).mockResolvedValue({
      status: "ok",
      data: SAMPLE_PROCEDURE,
    });
    const result = await addProcedure("p-1", "f-1", "pt-1", "2026-05-01", 50000);
    expect(commands.addProcedure).toHaveBeenCalledWith("p-1", "f-1", "pt-1", "2026-05-01", 50000);
    expect(result).toEqual({ success: true, data: SAMPLE_PROCEDURE });
  });

  it("returns failure result on command error", async () => {
    vi.mocked(commands.addProcedure).mockResolvedValue({
      status: "error",
      error: { code: "ProcedureInvalid", reasons: ["PatientIdEmpty"] },
    });
    const result = await addProcedure("p-1", null, "pt-1", "2026-05-01", 0);
    expect(result).toEqual({
      success: false,
      error: { code: "ProcedureInvalid", reasons: ["PatientIdEmpty"] },
    });
  });
});

// ---------------------------------------------------------------------------
// updateProcedure
// ---------------------------------------------------------------------------

describe("updateProcedure", () => {
  it("returns success result with updated procedure", async () => {
    vi.mocked(commands.updateProcedure).mockResolvedValue({
      status: "ok",
      data: { outcome: "Updated", procedure: SAMPLE_PROCEDURE },
    });
    const result = await updateProcedure(SAMPLE_RAW_PROCEDURE);
    expect(commands.updateProcedure).toHaveBeenCalledWith(SAMPLE_RAW_PROCEDURE);
    expect(result).toEqual({
      success: true,
      data: { outcome: "Updated", procedure: SAMPLE_PROCEDURE },
    });
  });

  it("returns failure result on command error", async () => {
    vi.mocked(commands.updateProcedure).mockResolvedValue({
      status: "error",
      error: { code: "ProcedureNotFound", procedure_id: "proc-1" },
    });
    const result = await updateProcedure(SAMPLE_RAW_PROCEDURE);
    expect(result).toEqual({
      success: false,
      error: { code: "ProcedureNotFound", procedure_id: "proc-1" },
    });
  });
});

// ---------------------------------------------------------------------------
// deleteProcedure (void result branch)
// ---------------------------------------------------------------------------

describe("#597 — write-off", () => {
  const writtenOff = { ...SAMPLE_PROCEDURE, written_off_on: "2026-12-12" };

  it("PRO-340: writeOffProcedure returns the written-off procedure", async () => {
    vi.mocked(commands.writeOffProcedure).mockResolvedValue({ status: "ok", data: writtenOff });
    const result = await writeOffProcedure("proc-1");
    expect(commands.writeOffProcedure).toHaveBeenCalledWith("proc-1");
    expect(result).toEqual({ success: true, data: writtenOff });
  });

  it("PRO-340A: writeOffProcedure returns its refusal", async () => {
    const error = { code: "ProcedureAlreadyWrittenOff" as const, procedure_id: "proc-1" };
    vi.mocked(commands.writeOffProcedure).mockResolvedValue({ status: "error", error });
    expect(await writeOffProcedure("proc-1")).toEqual({ success: false, error });
  });

  it("PRO-341: undoProcedureWriteOff returns the procedure, or its refusal", async () => {
    vi.mocked(commands.undoProcedureWriteOff).mockResolvedValueOnce({
      status: "ok",
      data: SAMPLE_PROCEDURE,
    });
    const error = { code: "ProcedureNotWrittenOff" as const, procedure_id: "proc-1" };
    vi.mocked(commands.undoProcedureWriteOff).mockResolvedValueOnce({ status: "error", error });

    expect(await undoProcedureWriteOff("proc-1")).toEqual({
      success: true,
      data: SAMPLE_PROCEDURE,
    });
    expect(await undoProcedureWriteOff("proc-1")).toEqual({ success: false, error });
    expect(commands.undoProcedureWriteOff).toHaveBeenCalledWith("proc-1");
  });

  it("PRO-344: getWrittenOffProcedures returns the list, or its error", async () => {
    vi.mocked(commands.getWrittenOffProcedures).mockResolvedValueOnce({
      status: "ok",
      data: [writtenOff],
    });
    const error = { code: "DatabaseError" as const };
    vi.mocked(commands.getWrittenOffProcedures).mockResolvedValueOnce({ status: "error", error });

    expect(await getWrittenOffProcedures()).toEqual({ success: true, data: [writtenOff] });
    expect(await getWrittenOffProcedures()).toEqual({ success: false, error });
  });
});

describe("deleteProcedure", () => {
  it("returns success with undefined data on ok", async () => {
    vi.mocked(commands.deleteProcedure).mockResolvedValue({
      status: "ok",
      data: null,
    });
    const result = await deleteProcedure("proc-1");
    expect(commands.deleteProcedure).toHaveBeenCalledWith("proc-1");
    expect(result).toEqual({ success: true, data: undefined });
  });

  it("returns failure result on command error", async () => {
    vi.mocked(commands.deleteProcedure).mockResolvedValue({
      status: "error",
      error: { code: "ProcedureDeleteBlocked" },
    });
    const result = await deleteProcedure("proc-1");
    expect(result).toEqual({ success: false, error: { code: "ProcedureDeleteBlocked" } });
  });
});

// ---------------------------------------------------------------------------
// fetchAllPatients / fetchAllFunds / fetchAllProcedureTypes
// ---------------------------------------------------------------------------

describe("fetchAllPatients", () => {
  it("returns success result with patients list", async () => {
    vi.mocked(commands.readAllPatients).mockResolvedValue({
      status: "ok",
      data: [SAMPLE_PATIENT],
    });
    const result = await fetchAllPatients();
    expect(result).toEqual({ success: true, data: [SAMPLE_PATIENT] });
  });

  it("passes typed PatientError through unchanged on command error", async () => {
    vi.mocked(commands.readAllPatients).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const result = await fetchAllPatients();
    expect(result).toEqual({ success: false, error: { code: "DatabaseError" } });
  });
});

describe("fetchAllFunds", () => {
  it("returns success result with funds list", async () => {
    vi.mocked(commands.readAllFunds).mockResolvedValue({
      status: "ok",
      data: [SAMPLE_FUND],
    });
    const result = await fetchAllFunds();
    expect(result).toEqual({ success: true, data: [SAMPLE_FUND] });
  });

  it("passes typed FundError through unchanged on command error", async () => {
    vi.mocked(commands.readAllFunds).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const result = await fetchAllFunds();
    expect(result).toEqual({ success: false, error: { code: "DatabaseError" } });
  });
});

describe("fetchAllProcedureTypes", () => {
  it("returns success result with procedure-type list", async () => {
    vi.mocked(commands.readAllProcedureTypes).mockResolvedValue({
      status: "ok",
      data: [SAMPLE_PROCEDURE_TYPE],
    });
    const result = await fetchAllProcedureTypes();
    expect(result).toEqual({ success: true, data: [SAMPLE_PROCEDURE_TYPE] });
  });

  it("passes typed ProcedureError through unchanged on command error", async () => {
    vi.mocked(commands.readAllProcedureTypes).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const result = await fetchAllProcedureTypes();
    expect(result).toEqual({ success: false, error: { code: "DatabaseError" } });
  });
});

// ---------------------------------------------------------------------------
// createNewPatient / createNewFund / createNewProcedureType
// ---------------------------------------------------------------------------

describe("createNewPatient", () => {
  it("forwards name + ssn and returns success", async () => {
    vi.mocked(commands.addPatient).mockResolvedValue({
      status: "ok",
      data: SAMPLE_PATIENT,
    });
    const result = await createNewPatient("Alice", "1234567890123");
    expect(commands.addPatient).toHaveBeenCalledWith("Alice", "1234567890123");
    expect(result).toEqual({ success: true, data: SAMPLE_PATIENT });
  });

  it("passes typed PatientError through unchanged on command error", async () => {
    vi.mocked(commands.addPatient).mockResolvedValue({
      status: "error",
      error: { code: "InvalidSsn" },
    });
    const result = await createNewPatient(null, null);
    expect(result).toEqual({ success: false, error: { code: "InvalidSsn" } });
  });
});

describe("createNewFund", () => {
  it("forwards identifier + name and returns success", async () => {
    vi.mocked(commands.addFund).mockResolvedValue({
      status: "ok",
      data: SAMPLE_FUND,
    });
    const result = await createNewFund("CPAM", "CPAM France");
    expect(commands.addFund).toHaveBeenCalledWith("CPAM", "CPAM France");
    expect(result).toEqual({ success: true, data: SAMPLE_FUND });
  });

  it("passes typed FundError through unchanged on command error", async () => {
    vi.mocked(commands.addFund).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const result = await createNewFund("CPAM", "CPAM France");
    expect(result).toEqual({ success: false, error: { code: "DatabaseError" } });
  });
});

describe("createNewProcedureType", () => {
  it("forwards args (defaultAmount null → 0) and returns success", async () => {
    vi.mocked(commands.addProcedureType).mockResolvedValue({
      status: "ok",
      data: SAMPLE_PROCEDURE_TYPE,
    });
    const result = await createNewProcedureType("Consultation", null, null);
    expect(commands.addProcedureType).toHaveBeenCalledWith("Consultation", 0, null);
    expect(result).toEqual({ success: true, data: SAMPLE_PROCEDURE_TYPE });
  });

  it("passes defaultAmount value verbatim when non-null", async () => {
    vi.mocked(commands.addProcedureType).mockResolvedValue({
      status: "ok",
      data: SAMPLE_PROCEDURE_TYPE,
    });
    await createNewProcedureType("Radio", 50000, "Imaging");
    expect(commands.addProcedureType).toHaveBeenCalledWith("Radio", 50000, "Imaging");
  });

  it("passes typed ProcedureError through unchanged on command error", async () => {
    vi.mocked(commands.addProcedureType).mockResolvedValue({
      status: "error",
      error: { code: "ProcedureTypeNameDuplicate" },
    });
    const result = await createNewProcedureType("Consultation", null, null);
    expect(result).toEqual({
      success: false,
      error: { code: "ProcedureTypeNameDuplicate" },
    });
  });
});
