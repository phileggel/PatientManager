import { describe, expect, it } from "vitest";
import type {
  ExpectedPaymentMethod,
  ProcedureOrchestrationError,
  ProcedureStatus,
} from "@/bindings";
import { makePatient } from "@/tests/patient.factory";
import {
  cashPaymentNote,
  formatProcedureOrchestrationError,
  newPatientMessages,
} from "./presenter";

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
    expect(formatProcedureOrchestrationError({ code: "ExpectedPaymentMethodNotEditable" })).toEqual(
      {
        key: "procedure:errors.expected_payment_method_not_editable",
      },
    );
    expect(formatProcedureOrchestrationError({ code: "RefundProcedureNotEditable" })).toEqual({
      key: "procedure:errors.refund_not_editable",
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

describe("newPatientMessages — what the new-patient form shows of a refusal", () => {
  const holder = makePatient({ id: "p1" });

  it.each([
    ["NameEmpty", { name: { key: "procedure:form_errors.patient_name_missing" } }],
    ["InvalidSsn", { submit: { key: "patient:errors.invalid_ssn" } }],
    ["NonAnonymousRequiresName", { submit: { key: "patient:errors.non_anonymous_requires_name" } }],
    ["PatientNotFound", { submit: { key: "patient:errors.patient_not_found" } }],
    ["DatabaseError", { submit: { key: "patient:errors.database_error" } }],
  ] as const)("%s", (code, messages) => {
    expect(newPatientMessages({ code }, [])).toEqual(messages);
  });

  it("PAT-015: names who holds the SSN, when it is known", () => {
    const err = { code: "SsnAlreadyUsed", patient_id: "p1" } as const;

    expect(newPatientMessages(err, [holder])).toEqual({
      ssn: { key: "patient:errors.ssn_already_used", params: { name: "Marie Dupont" } },
    });
    expect(newPatientMessages(err, [])).toEqual({
      ssn: { key: "patient:errors.ssn_already_used_unnamed" },
    });
  });
});

describe("cashPaymentNote", () => {
  const WITH_PROCEDURE = { key: "form.cash_payment.with_procedure" };
  const recorded = (status: ProcedureStatus, isPaidByOwnCash = false, paidOn = "2026-12-14") => ({
    status,
    procedureDate: "2026-12-14",
    isPaidByOwnCash,
    paidOn: isPaidByOwnCash ? paidOn : null,
  });
  const OTHERS: ExpectedPaymentMethod[] = ["FUND", "CHECK", "BANK_CARD"];

  it("PRC-040: a procedure added, or waiting, is paid in cash by the save", () => {
    expect(cashPaymentNote({ method: "CASH", amount: 45 })).toEqual(WITH_PROCEDURE);
    const waiting = { method: "CASH", amount: 45, recorded: recorded("CREATED") } as const;
    expect(cashPaymentNote(waiting)).toEqual(WITH_PROCEDURE);
  });

  it.each([null, 0, -45])("PRC-040: nothing is announced for an amount of %s", (amount) => {
    expect(cashPaymentNote({ method: "CASH", amount })).toBeNull();
  });

  it.each(OTHERS)("PRC-040: nothing is announced for %s", (method) => {
    expect(cashPaymentNote({ method, amount: 45 })).toBeNull();
  });

  it("PRO-365A: nothing is announced for the rest of an imported procedure", () => {
    const imported = recorded("IMPORT_FUND_PAID");
    expect(cashPaymentNote({ method: "CASH", amount: 45, recorded: imported })).toBeNull();
  });

  it("PRC-040, PRC-041: a payment is told with the procedure, or on its own day", () => {
    const own = recorded("DIRECTLY_PAID", true);
    const late = recorded("DIRECTLY_PAID", true, "2026-12-20");
    expect(cashPaymentNote({ method: "CASH", amount: 45, recorded: own })).toEqual(WITH_PROCEDURE);
    expect(cashPaymentNote({ method: "CASH", amount: 45, recorded: late })).toEqual({
      key: "form.cash_payment.paid_on",
      paidOn: "2026-12-20",
    });
  });

  it.each(OTHERS)("PRC-042: %s removes the payment", (method) => {
    const own = recorded("DIRECTLY_PAID", true);
    expect(cashPaymentNote({ method, amount: 0, recorded: own })).toEqual({
      key: "form.cash_payment.removed_and_waits",
    });
  });

  it("PRC-043: no amount removes the payment; an empty field announces nothing", () => {
    const own = recorded("DIRECTLY_PAID", true);
    expect(cashPaymentNote({ method: "CASH", amount: 0, recorded: own })).toEqual({
      key: "form.cash_payment.removed",
    });
    expect(cashPaymentNote({ method: "CASH", amount: null, recorded: own })).toBeNull();
  });
});
