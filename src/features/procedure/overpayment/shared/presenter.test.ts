import { describe, expect, it } from "vitest";
import type { OverpaymentError } from "@/bindings";
import { formatOverpaymentError, gapText, refundFieldErrorKeys, statusNameKey } from "./presenter";

/**
 * Layer 3 (F27 typed-error pipeline): pure code → i18n key mapping for the
 * overpayment use case. No runtime dependency on i18next.
 */
describe("formatOverpaymentError", () => {
  // --- OverpaymentTask variants ---

  it("maps SourceProcedureNotFound to its key, no params (id not user-meaningful in toast)", () => {
    const err: OverpaymentError = { code: "SourceProcedureNotFound", id: "proc-1" };
    expect(formatOverpaymentError(err)).toEqual({
      key: "overpayment:errors.source_procedure_not_found",
    });
  });

  it("maps SourceNotRefundable (REF-010) to its key, no params", () => {
    const err: OverpaymentError = { code: "SourceNotRefundable" };
    expect(formatOverpaymentError(err)).toEqual({
      key: "overpayment:errors.source_not_refundable",
    });
  });

  it("maps BankAccountNotFound (REF-070) to its key, no params", () => {
    const err: OverpaymentError = { code: "BankAccountNotFound", id: "acc-1" };
    expect(formatOverpaymentError(err)).toEqual({
      key: "overpayment:errors.bank_account_not_found",
    });
  });

  it("maps SourceHasNoFund to its key, no params", () => {
    const err: OverpaymentError = { code: "SourceHasNoFund", id: "proc-1" };
    expect(formatOverpaymentError(err)).toEqual({
      key: "overpayment:errors.source_has_no_fund",
    });
  });

  it("maps RefundRecordNotFound (REF-210) to its key", () => {
    const err: OverpaymentError = { code: "RefundRecordNotFound" };
    expect(formatOverpaymentError(err)).toEqual({
      key: "overpayment:errors.refund_record_not_found",
    });
  });

  it("maps OverpaymentTask::DatabaseError to its key", () => {
    const err: OverpaymentError = { code: "DatabaseError" };
    expect(formatOverpaymentError(err)).toEqual({
      key: "overpayment:errors.database_error",
    });
  });

  it("maps RefundGroupInvalid (REF-100) to the text of a failure that wrote nothing", () => {
    expect(formatOverpaymentError({ code: "RefundGroupInvalid" })).toEqual({
      key: "overpayment:errors.database_error",
    });
  });

  it("maps LineNotLinkable to its own text (REF-254)", () => {
    expect(formatOverpaymentError({ code: "LineNotLinkable" })).toEqual({
      key: "overpayment:errors.line_not_linkable",
    });
  });

  // --- ProcedureError (BC) variants reachable via the composite ---

  it("maps ProcedureNotFound (mid-flight source disappears) to source_procedure_not_found, no params", () => {
    const err: OverpaymentError = { code: "ProcedureNotFound", procedure_id: "p-1" };
    expect(formatOverpaymentError(err)).toEqual({
      key: "overpayment:errors.source_procedure_not_found",
    });
  });

  it("maps ProcedureError::DatabaseError to the generic database_error key", () => {
    // Intentional collision: both arms emit { code: "DatabaseError" } on the wire.
    const err: OverpaymentError = { code: "DatabaseError" };
    expect(formatOverpaymentError(err)).toEqual({
      key: "overpayment:errors.database_error",
    });
  });
});

describe("refundFieldErrorKeys (REF-045)", () => {
  it.each([
    ["DateMissing", "refundDate", "overpayment:error.refund_date_required"],
    ["DateInvalid", "refundDate", "overpayment:error.refund_date_invalid"],
    ["DateInFuture", "refundDate", "overpayment:error.refund_date_future"],
    ["DateBeforePayment", "refundDate", "overpayment:error.refund_date_before_payment"],
    ["TransferTypeMissing", "transferType", "overpayment:error.payment_method"],
    ["TransferTypeRejected", "transferType", "overpayment:errors.transfer_type_rejected"],
    ["BankAccountMissing", "bankAccountId", "overpayment:error.bank_account"],
    ["ReasonTooLong", "reason", "overpayment:error.reason_too_long"],
  ] as const)("places %s under %s", (reason, field, key) => {
    expect(refundFieldErrorKeys({ code: "OverpaymentInvalid", reasons: [reason] })).toEqual({
      [field]: key,
    });
  });

  it("names no field for another refusal", () => {
    expect(refundFieldErrorKeys({ code: "SourceNotRefundable" })).toBeNull();
  });
});

describe("statusNameKey", () => {
  it.each([
    ["FUND_PAID", "procedure:status.paid"],
    ["IMPORT_FUND_PAID", "procedure:status.import_fund_paid"],
    ["RECONCILED", "procedure:status.reconciled"],
  ] as const)("names %s by %s", (status, key) => {
    expect(statusNameKey(status)).toBe(key);
  });
});

describe("gapText (REF-252)", () => {
  it.each([
    [0, null],
    [3200, { key: "overpayment:link.gap_more", amount: 3200 }],
    [-1800, { key: "overpayment:link.gap_less", amount: 1800 }],
  ])("a gap of %i", (gap, expected) => {
    expect(gapText(gap)).toEqual(expected);
  });
});
