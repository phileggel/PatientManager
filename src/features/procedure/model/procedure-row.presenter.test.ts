/// <reference types="vitest/globals" />

import { makeFund } from "@/tests/fund.factory";
import { makePatient } from "@/tests/patient.factory";
import {
  makeActions,
  makeListedProcedure,
  makeProcedure,
  makeProcedureType,
} from "@/tests/procedure.factory";
import { toProcedureRow } from "./procedure-row.presenter";
import type { ProcedureRowReferenceData } from "./procedure-row.types";

// ============================================================================
// Test Helpers & Mocks
// ============================================================================

const createMockReferenceData = (
  overrides?: Partial<ProcedureRowReferenceData>,
): ProcedureRowReferenceData => ({
  patients: [makePatient()],
  funds: [makeFund()],
  procedureTypes: [makeProcedureType()],
  ...overrides,
});

// ============================================================================
// toProcedureRow Tests - Complete Conversions
// ============================================================================

describe("toProcedureRow - Complete Conversions", () => {
  test("converts complete Procedure with all references found", () => {
    const procedure = makeProcedure();
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    // UI metadata
    expect(result.rowId).toBeDefined();
    expect(result.isDraft).toBe(false);
    expect(result.id).toBe("procedure-1");

    // Patient data
    expect(result.patientId).toBe("patient-1");
    expect(result.patientName).toBe("Marie Dupont");
    expect(result.ssn).toBe("1234567890123");

    // Fund data
    expect(result.fundId).toBe("fund-1");
    expect(result.fundIdentifier).toBe("440");
    expect(result.fundName).toBe("CPAM Loire-Atlantique");

    // Procedure type data
    expect(result.procedureTypeId).toBe("procedure-type-1");
    expect(result.procedureName).toBe("Consultation");

    // Procedure data — amounts are in euros (converted from thousandths in the mapper)
    expect(result.procedureDate).toBe("2026-01-15");
    expect(result.billedAmount).toBe(50.0); // 50000 thousandths → 50.00€
  });

  test("PRO-310, PRO-331, PRO-332: carries what the backend says of the procedure", () => {
    const line = makeListedProcedure(makeProcedure(), {
      is_overdue: true,
      awaited_amount: 20000,
      awaited_from: { kind: "Patient" },
      actions: makeActions({ can_edit: false, can_refund: true }),
    });

    const result = toProcedureRow(line, createMockReferenceData());

    expect(result.isOverdue).toBe(true);
    expect(result.awaitedAmount).toBe(20);
    expect(result.awaitedFrom).toEqual({ kind: "Patient" });
    expect(result.actions).toEqual(line.actions);
  });

  test("generates unique rowId for each conversion", () => {
    const procedure = makeProcedure();
    const referenceData = createMockReferenceData();

    const result1 = toProcedureRow(makeListedProcedure(procedure), referenceData);
    const result2 = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result1.rowId).not.toBe(result2.rowId);
  });
});

// ============================================================================
// toProcedureRow Tests - Missing References
// ============================================================================

describe("toProcedureRow - Missing References", () => {
  test("handles missing patient reference (ID exists but not in referenceData)", () => {
    const procedure = makeProcedure({ patient_id: "patient-999" });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.patientId).toBe("patient-999");
    expect(result.patientName).toBeNull();
    expect(result.ssn).toBeNull();
  });

  test("handles missing fund reference (ID exists but not in referenceData)", () => {
    const procedure = makeProcedure({ fund_id: "fund-999" });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.fundId).toBe("fund-999");
    expect(result.fundIdentifier).toBeNull();
    expect(result.fundName).toBeNull();
  });

  test("handles missing procedure type reference (ID exists but not in referenceData)", () => {
    const procedure = makeProcedure({ procedure_type_id: "type-999" });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.procedureTypeId).toBe("type-999");
    expect(result.procedureName).toBeNull();
  });

  test("handles empty reference data arrays", () => {
    const procedure = makeProcedure();
    const referenceData: ProcedureRowReferenceData = {
      patients: [],
      funds: [],
      procedureTypes: [],
    };

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.patientId).toBe("patient-1");
    expect(result.patientName).toBeNull();

    expect(result.fundId).toBe("fund-1");
    expect(result.fundIdentifier).toBeNull();

    expect(result.procedureTypeId).toBe("procedure-type-1");
    expect(result.procedureName).toBeNull();
  });
});

// ============================================================================
// toProcedureRow Tests - Null Foreign Keys
// ============================================================================

describe("toProcedureRow - Null Foreign Keys", () => {
  test("handles missing patient when patient_id doesn't exist in references", () => {
    const procedure = makeProcedure({ patient_id: "non-existent-patient" });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.patientId).toBe("non-existent-patient");
    expect(result.patientName).toBeNull();
    expect(result.ssn).toBeNull();
  });

  test("handles null fund_id", () => {
    const procedure = makeProcedure({ fund_id: null });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.fundId).toBeNull();
    expect(result.fundIdentifier).toBeNull();
    expect(result.fundName).toBeNull();
  });

  test("handles missing procedure type when procedure_type_id doesn't exist in references", () => {
    const procedure = makeProcedure({ procedure_type_id: "non-existent-type" });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.procedureTypeId).toBe("non-existent-type");
    expect(result.procedureName).toBeNull();
  });

  test("handles procedure with only nullable fund_id as null", () => {
    const procedure = makeProcedure({
      fund_id: null,
    });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    // Should still create a valid ProcedureRow
    expect(result.rowId).toBeDefined();
    expect(result.isDraft).toBe(false);
    expect(result.procedureDate).toBe("2026-01-15");
    expect(result.billedAmount).toBe(50.0); // 50000 thousandths → 50.00€

    // Fund fields should be null
    expect(result.fundId).toBeNull();
    expect(result.fundIdentifier).toBeNull();
    expect(result.fundName).toBeNull();

    // Other fields should still be populated
    expect(result.patientId).toBe("patient-1");
    expect(result.procedureTypeId).toBe("procedure-type-1");
  });
});

// ============================================================================
// toProcedureRow Tests - Multiple References
// ============================================================================

describe("toProcedureRow - Multiple References", () => {
  test("finds correct reference when multiple exist", () => {
    const patient1 = makePatient({ id: "patient-1" });
    const patient2 = makePatient({ id: "patient-2" });
    const patient3 = makePatient({ id: "patient-3" });

    const procedure = makeProcedure({ patient_id: "patient-2" });
    const referenceData = createMockReferenceData({
      patients: [patient1, patient2, patient3],
    });

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.patientName).toBe("Marie Dupont");
  });

  test("finds correct fund among multiple", () => {
    const fund1 = makeFund({ id: "fund-1", fund_identifier: "001", name: "Fund A" });
    const fund2 = makeFund({ id: "fund-2", fund_identifier: "002", name: "Fund B" });
    const fund3 = makeFund({ id: "fund-3", fund_identifier: "003", name: "Fund C" });

    const procedure = makeProcedure({ fund_id: "fund-3" });
    const referenceData = createMockReferenceData({
      funds: [fund1, fund2, fund3],
    });

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.fundIdentifier).toBe("003");
    expect(result.fundName).toBe("Fund C");
  });

  test("finds correct procedure type among multiple", () => {
    const type1 = makeProcedureType({ id: "type-1", name: "Type A" });
    const type2 = makeProcedureType({ id: "type-2", name: "Type B" });
    const type3 = makeProcedureType({ id: "type-3", name: "Type C" });

    const procedure = makeProcedure({ procedure_type_id: "type-1" });
    const referenceData = createMockReferenceData({
      procedureTypes: [type1, type2, type3],
    });

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.procedureName).toBe("Type A");
  });
});

// ============================================================================
// toProcedureRow Tests - Edge Cases
// ============================================================================

describe("toProcedureRow - Edge Cases", () => {
  test("handles procedure with zero amount", () => {
    const procedure = makeProcedure({ billed_amount: 0 });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.billedAmount).toBe(0);
  });

  test("handles procedure with negative amount (edge case)", () => {
    const procedure = makeProcedure({ billed_amount: -50000 }); // -50.00€ in thousandths
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.billedAmount).toBe(-50.0);
  });

  test("handles procedure with very large amount", () => {
    const procedure = makeProcedure({ billed_amount: 1000000000 }); // 1,000,000€ in thousandths
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.billedAmount).toBe(1000000);
  });

  test("preserves date string exactly as provided", () => {
    const procedure = makeProcedure({ procedure_date: "2026-12-31" });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.procedureDate).toBe("2026-12-31");
  });

  test("paidAmount converts thousandths to euros when not null", () => {
    const procedure = makeProcedure({ paid_amount: 42500 });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.paidAmount).toBe(42.5);
  });

  test("returns null patient data when procedure.patient_id is empty string", () => {
    const procedure = makeProcedure({ patient_id: "" });
    const referenceData = createMockReferenceData();

    const result = toProcedureRow(makeListedProcedure(procedure), referenceData);

    expect(result.patientName).toBeNull();
    expect(result.ssn).toBeNull();
  });
});
