import { describe, expect, it } from "vitest";
import type { Fund, Patient, PatientError } from "@/bindings";
import { makePatient } from "@/tests/patient.factory";
import {
  formatPatientDeletionError,
  formatPatientError,
  isNameMissing,
  PatientPresenter,
  ssnAlreadyUsedMessage,
} from "./presenter";

/**
 * PatientPresenter - Gold Test Suite
 *
 * CRITICAL: This test suite validates edge cases that can cause silent failures:
 * - Null/undefined field handling in toFormData()
 * - Safe string conversions with fallback values
 *
 * This ensures the presenter pattern handles all data variations robustly,
 * preventing rendering issues and type errors.
 */

describe("PatientPresenter", () => {
  describe("toFormData - Happy Path", () => {
    it("transforms complete Patient with all fields populated", () => {
      const patient: Patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: "1234567890123",
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: "",
        latest_procedure_amount: null,
        temp_id: null,
      };

      const result = PatientPresenter.toFormData(patient);

      expect(result).toEqual({
        name: "John Doe",
        ssn: "1234567890123",
      });
    });
  });

  describe("toFormData - Edge Cases (CRITICAL)", () => {
    it("handles undefined name by using fallback", () => {
      const patient = {
        id: "patient-1",
        name: undefined,
        ssn: "1234567890123",
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: null,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toFormData(patient);

      expect(result.name).toBe("");
    });

    it("handles null name by using fallback", () => {
      const patient = {
        id: "patient-1",
        name: null,
        ssn: "1234567890123",
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: null,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toFormData(patient);

      expect(result.name).toBe("");
    });

    it("handles undefined SSN by using fallback", () => {
      const patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: undefined,
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: null,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toFormData(patient);

      expect(result.ssn).toBe("");
    });

    it("handles null SSN by using fallback", () => {
      const patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: null,
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: null,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toFormData(patient);

      expect(result.ssn).toBe("");
    });

    it("handles all editable fields undefined/null simultaneously", () => {
      const patient = {
        id: "patient-1",
        name: undefined,
        ssn: undefined,
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: null,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toFormData(patient);

      expect(result).toEqual({
        name: "",
        ssn: "",
      });
    });
  });

  describe("toRow - Happy Path", () => {
    it("transforms complete Patient to row data without funds", () => {
      const patient: Patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: "1234567890123",
        is_anonymous: false,
        temp_id: null,
        latest_procedure_type: "X-Ray",
        latest_fund: "fund-uuid-1",
        latest_date: "2025-01-15",
        latest_procedure_amount: 150.5,
      };

      const result = PatientPresenter.toRow(patient);

      expect(result).toEqual({
        rowId: expect.any(String),
        id: "patient-1",
        name: "John Doe",
        ssn: "1234567890123",
        latestFund: "fund-uuid-1",
        latestDate: "2025-01-15",
        isAnonymous: false,
      });
      expect(result.rowId).toHaveLength(36); // UUID format
    });

    it("resolves latestFund to 'identifier (name)' when funds are provided", () => {
      const patient: Patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: "1234567890123",
        is_anonymous: false,
        temp_id: null,
        latest_procedure_type: null,
        latest_fund: "fund-uuid-1",
        latest_date: "2025-01-15",
        latest_procedure_amount: null,
      };
      const funds: Fund[] = [
        { id: "fund-uuid-1", fund_identifier: "440", name: "CPAM Loire-Atlantique", temp_id: null },
        { id: "fund-uuid-2", fund_identifier: "750", name: "MGEN Paris", temp_id: null },
      ];

      const result = PatientPresenter.toRow(patient, funds);

      expect(result.latestFund).toBe("440 (CPAM Loire-Atlantique)");
    });

    it("keeps raw value when fund id not found in funds list", () => {
      const patient: Patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: null,
        is_anonymous: false,
        temp_id: null,
        latest_procedure_type: null,
        latest_fund: "fund-unknown",
        latest_date: "",
        latest_procedure_amount: null,
      };
      const funds: Fund[] = [
        { id: "fund-uuid-1", fund_identifier: "440", name: "CPAM Loire-Atlantique", temp_id: null },
      ];

      const result = PatientPresenter.toRow(patient, funds);

      expect(result.latestFund).toBe("fund-unknown");
    });

    it("keeps null when latest_fund is null even with funds provided", () => {
      const patient: Patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: null,
        is_anonymous: false,
        temp_id: null,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: "",
        latest_procedure_amount: null,
      };
      const funds: Fund[] = [
        { id: "fund-uuid-1", fund_identifier: "440", name: "CPAM Loire-Atlantique", temp_id: null },
      ];

      const result = PatientPresenter.toRow(patient, funds);

      expect(result.latestFund).toBeNull();
    });
  });

  describe("formatPatientDeletionError (PRO-296)", () => {
    it("ticket #591: maps PatientInUse to the in_use key with the count", () => {
      expect(formatPatientDeletionError({ code: "PatientInUse", procedure_count: 2 })).toEqual({
        key: "patient:errors.in_use",
        params: { count: 2 },
      });
    });

    it("ticket #591: maps any other deletion failure to the database error key", () => {
      expect(formatPatientDeletionError({ code: "DatabaseError" })).toEqual({
        key: "patient:errors.database_error",
      });
    });
  });

  describe("formatPatientError - F27 Layer 3 (pure code → key mapping)", () => {
    it("maps NameEmpty to the patient:errors.name_empty key, no params", () => {
      const err: PatientError = { code: "NameEmpty" };
      expect(formatPatientError(err)).toEqual({ key: "patient:errors.name_empty" });
    });

    it("maps NonAnonymousRequiresName to its dedicated key", () => {
      const err: PatientError = { code: "NonAnonymousRequiresName" };
      expect(formatPatientError(err)).toEqual({
        key: "patient:errors.non_anonymous_requires_name",
      });
    });

    it("maps InvalidSsn to the invalid_ssn key WITHOUT a payload (SSN is PII)", () => {
      const err: PatientError = { code: "InvalidSsn" };
      const result = formatPatientError(err);
      expect(result).toEqual({ key: "patient:errors.invalid_ssn" });
      expect(result.params).toBeUndefined();
    });

    it("PAT-015: names the patient who holds the SSN, or says another patient does", () => {
      const err: PatientError = { code: "SsnAlreadyUsed", patient_id: "patient-1" };
      const unnamed = { key: "patient:errors.ssn_already_used_unnamed" };
      expect(ssnAlreadyUsedMessage(err, [makePatient()])).toEqual({
        key: "patient:errors.ssn_already_used",
        params: { name: "Marie Dupont" },
      });
      expect(ssnAlreadyUsedMessage(err, [{ ...makePatient(), name: null }])).toEqual(unnamed);
      expect(ssnAlreadyUsedMessage(err, [])).toEqual(unnamed);
      expect(ssnAlreadyUsedMessage({ code: "InvalidSsn" }, [makePatient()])).toBeNull();
    });

    it("reads both name refusals, and only those, as a missing name", () => {
      expect(isNameMissing({ code: "NameEmpty" })).toBe(true);
      expect(isNameMissing({ code: "NonAnonymousRequiresName" })).toBe(true);
      expect(isNameMissing({ code: "InvalidSsn" })).toBe(false);
      expect(isNameMissing({ code: "DatabaseError" })).toBe(false);
    });

    it("maps PatientNotFound to its key", () => {
      const err: PatientError = { code: "PatientNotFound" };
      expect(formatPatientError(err)).toEqual({ key: "patient:errors.patient_not_found" });
    });

    it("maps DatabaseError to the database_error key", () => {
      const err: PatientError = { code: "DatabaseError" };
      expect(formatPatientError(err)).toEqual({ key: "patient:errors.database_error" });
    });
  });

  describe("toRow - Edge Cases", () => {
    it("handles undefined name with fallback to null", () => {
      const patient = {
        id: "patient-1",
        name: undefined,
        ssn: "1234567890123",
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: null,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toRow(patient);

      expect(result.name).toBeNull();
    });

    it("handles undefined SSN with fallback to null", () => {
      const patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: undefined,
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: null,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toRow(patient);

      expect(result.ssn).toBeNull();
    });

    it("handles undefined latest_fund with fallback to null", () => {
      const patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: "1234567890123",
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: undefined,
        latest_date: null,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toRow(patient);

      expect(result.latestFund).toBeNull();
    });

    it("handles undefined latest_date with fallback to null", () => {
      const patient = {
        id: "patient-1",
        name: "John Doe",
        ssn: "1234567890123",
        is_anonymous: false,
        latest_procedure_type: null,
        latest_fund: null,
        latest_date: undefined,
        latest_procedure_amount: null,
      } as unknown as Patient;

      const result = PatientPresenter.toRow(patient);

      expect(result.latestDate).toBeNull();
    });
  });
});
