import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Patient, Procedure, RawProcedure } from "@/bindings";
import { makeListedProcedure } from "@/tests/procedure.factory";

// ---------------------------------------------------------------------------
// Mocks — declared before importing the module under test
// ---------------------------------------------------------------------------

vi.mock("@/bindings", () => ({
  commands: {
    readAllProcedures: vi.fn(),
    getProcedureStatistics: vi.fn(),
    addProcedure: vi.fn(),
    updateProcedure: vi.fn(),
    deleteProcedure: vi.fn(),
    addPatient: vi.fn(),
    chooseRecordedPatient: vi.fn(),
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
  chooseRecordedPatient,
  createNewPatient,
  deleteProcedure,
  getProcedureStatistics,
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
  expected_payment_method: "FUND",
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

const SAMPLE_RAW_PROCEDURE: RawProcedure = {
  id: "proc-1",
  patient_id: "p-1",
  fund_id: null,
  procedure_type_id: "pt-1",
  procedure_date: "2026-05-01",
  billed_amount: 50000,
  expected_payment_method: "FUND",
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
      data: [makeListedProcedure(SAMPLE_PROCEDURE, { is_overdue: true })],
    });
    const result = await readAllProcedures();
    expect(result).toEqual({
      success: true,
      data: [makeListedProcedure(SAMPLE_PROCEDURE, { is_overdue: true })],
    });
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

describe("getProcedureStatistics", () => {
  it("sends the ids and answers the statistics or the typed error", async () => {
    const statistics = {
      patient_count: 1,
      procedure_count: 2,
      billed_total: 90000,
      received_total: 45000,
      awaited_total: 45000,
    };
    vi.mocked(commands.getProcedureStatistics)
      .mockResolvedValueOnce({ status: "ok", data: statistics })
      .mockResolvedValueOnce({ status: "error", error: { code: "DatabaseError" } });

    expect(await getProcedureStatistics(["a", "b"])).toEqual({ success: true, data: statistics });
    expect(commands.getProcedureStatistics).toHaveBeenCalledWith(["a", "b"]);
    expect(await getProcedureStatistics(["a"])).toEqual({
      success: false,
      error: { code: "DatabaseError" },
    });
  });
});

// ---------------------------------------------------------------------------
// addProcedure
// ---------------------------------------------------------------------------

describe("addProcedure", () => {
  it("sends the fields and returns success", async () => {
    vi.mocked(commands.addProcedure).mockResolvedValue({
      status: "ok",
      data: SAMPLE_PROCEDURE,
    });
    const result = await addProcedure("p-1", "f-1", "pt-1", "2026-05-01", 50000, "CHECK", true);
    expect(commands.addProcedure).toHaveBeenCalledWith({
      patient_id: "p-1",
      fund_id: "f-1",
      procedure_type_id: "pt-1",
      procedure_date: "2026-05-01",
      billed_amount: 50000,
      expected_payment_method: "CHECK",
      is_confirmed: true,
    });
    expect(result).toEqual({ success: true, data: SAMPLE_PROCEDURE });
  });

  it("returns failure result on command error", async () => {
    vi.mocked(commands.addProcedure).mockResolvedValue({
      status: "error",
      error: { code: "ProcedureInvalid", reasons: ["PatientIdEmpty"] },
    });
    const result = await addProcedure("p-1", null, "pt-1", "2026-05-01", 0, "FUND", false);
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
    const line = makeListedProcedure(writtenOff);
    vi.mocked(commands.getWrittenOffProcedures).mockResolvedValueOnce({
      status: "ok",
      data: [line],
    });
    const error = { code: "DatabaseError" as const };
    vi.mocked(commands.getWrittenOffProcedures).mockResolvedValueOnce({ status: "error", error });

    expect(await getWrittenOffProcedures()).toEqual({ success: true, data: [line] });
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
// createNewPatient
// ---------------------------------------------------------------------------

describe("createNewPatient", () => {
  it("forwards name + ssn and returns success", async () => {
    vi.mocked(commands.addPatient).mockResolvedValue({
      status: "ok",
      data: SAMPLE_PATIENT,
    });
    const result = await createNewPatient("Alice", "1234567890123", true);
    expect(commands.addPatient).toHaveBeenCalledWith("Alice", "1234567890123", true);
    expect(result).toEqual({ success: true, data: SAMPLE_PATIENT });
  });

  it("passes the typed error through unchanged on command error", async () => {
    vi.mocked(commands.addPatient).mockResolvedValue({
      status: "error",
      error: { code: "InvalidSsn" },
    });
    const result = await createNewPatient(null, null, false);
    expect(result).toEqual({ success: false, error: { code: "InvalidSsn" } });
  });
});

describe("chooseRecordedPatient (PAT-026)", () => {
  it("gives the patient chosen, with the SSN typed", async () => {
    vi.mocked(commands.chooseRecordedPatient).mockResolvedValue({
      status: "ok",
      data: SAMPLE_PATIENT,
    });
    expect(await chooseRecordedPatient("p1", "1234567890123")).toEqual({
      success: true,
      data: SAMPLE_PATIENT,
    });
    expect(commands.chooseRecordedPatient).toHaveBeenCalledWith("p1", "1234567890123");
  });

  it("gives the typed error", async () => {
    vi.mocked(commands.chooseRecordedPatient).mockResolvedValue({
      status: "error",
      error: { code: "PatientNotFound" },
    });
    expect(await chooseRecordedPatient("p1", null)).toEqual({
      success: false,
      error: { code: "PatientNotFound" },
    });
  });
});
