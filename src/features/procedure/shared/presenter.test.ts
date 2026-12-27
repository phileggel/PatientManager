import { describe, expect, it } from "vitest";
import type { ProcedureOrchestrationError } from "@/bindings";
import { formatProcedureOrchestrationError } from "./presenter";

describe("formatProcedureOrchestrationError - F27 Layer 3 (pure code → key mapping)", () => {
  // --- ProcedureOrchestrationTask (use-case guards) ---
  it("maps PatientNotFound to its key WITH the patient id as a param", () => {
    const err: ProcedureOrchestrationError = { code: "PatientNotFound", patient_id: "pat-9" };
    expect(formatProcedureOrchestrationError(err)).toEqual({
      key: "procedure:errors.patient_not_found",
      params: { id: "pat-9" },
    });
  });

  it("maps FundNotFound to its key WITH the fund id as a param", () => {
    const err: ProcedureOrchestrationError = { code: "FundNotFound", fund_id: "fund-3" };
    expect(formatProcedureOrchestrationError(err)).toEqual({
      key: "procedure:errors.fund_not_found",
      params: { id: "fund-3" },
    });
  });

  it("maps ProcedureDeleteBlocked to its key, no params", () => {
    const err: ProcedureOrchestrationError = { code: "ProcedureDeleteBlocked" };
    expect(formatProcedureOrchestrationError(err)).toEqual({
      key: "procedure:errors.delete_blocked",
    });
  });

  it("PRO-190, REF-200: maps each refusal of an edit to its key", () => {
    expect(formatProcedureOrchestrationError({ code: "ProcedureEditTypeOnly" })).toEqual({
      key: "procedure:errors.edit_type_only",
    });
    expect(formatProcedureOrchestrationError({ code: "RefundProcedureNotEditable" })).toEqual({
      key: "procedure:errors.refund_not_editable",
    });
  });

  it("PRO-125: maps ProcedureInvalid to the required-fields message", () => {
    const err: ProcedureOrchestrationError = {
      code: "ProcedureInvalid",
      reasons: ["PatientIdEmpty", "ProcedureDateEmpty"],
    };
    expect(formatProcedureOrchestrationError(err)).toEqual({
      key: "procedure:error.invalid_fields",
    });
  });

  // --- ProcedureError (BC arm), incl. the new ProcedureNotFound ---
  it("maps ProcedureNotFound to its key WITH the procedure id as a param", () => {
    const err: ProcedureOrchestrationError = { code: "ProcedureNotFound", procedure_id: "proc-2" };
    expect(formatProcedureOrchestrationError(err)).toEqual({
      key: "procedure:errors.procedure_not_found",
      params: { id: "proc-2" },
    });
  });

  it("maps ProcedureTypeNotFound to its key WITH the type id as a param", () => {
    const err: ProcedureOrchestrationError = {
      code: "ProcedureTypeNotFound",
      procedure_type_id: "pt-1",
    };
    expect(formatProcedureOrchestrationError(err)).toEqual({
      key: "procedure:errors.procedure_type_not_found",
      params: { id: "pt-1" },
    });
  });

  it("maps the remaining BC variants to their keys without params", () => {
    const cases: Array<[ProcedureOrchestrationError, string]> = [
      [{ code: "ProcedureTypeNameEmpty" }, "procedure:errors.procedure_type_name_empty"],
      [{ code: "DefaultAmountNegative" }, "procedure:errors.default_amount_negative"],
      [{ code: "ProcedureTypeNameDuplicate" }, "procedure:errors.procedure_type_name_duplicate"],
      [{ code: "ReservedTypeNotMutable" }, "procedure:errors.reserved_type_not_mutable"],
      [{ code: "RefundReasonTooLong" }, "procedure:errors.refund_reason_too_long"],
      [{ code: "InvalidRefundDateFormat" }, "procedure:errors.invalid_refund_date_format"],
      [{ code: "ProcedureTypeInUse", procedure_count: 2 }, "procedure:errors.database_error"],
      [{ code: "DatabaseError" }, "procedure:errors.database_error"],
      [{ code: "UnpaidPeriodInvalid" }, "procedure:errors.unpaid_period_invalid"],
    ];
    for (const [err, key] of cases) {
      expect(formatProcedureOrchestrationError(err)).toEqual({ key });
    }
  });
});
