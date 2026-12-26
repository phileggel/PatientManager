import { describe, expect, it } from "vitest";
import type { FundPaymentManualManagementError } from "@/bindings";
import { formatManualManagementError, paymentFieldErrorKeys } from "./errorPresenter";

describe("formatManualManagementError", () => {
  it("maps the use-case guards + reachable lookups to specific keys", () => {
    const cases: Array<[FundPaymentManualManagementError["code"], string]> = [
      ["GroupLocked", "fund-payment:errors.group_locked"],
      ["GroupHoldsRefund", "fund-payment:errors.group_holds_refund"],
      ["RefundGroupProtected", "fund-payment:errors.refund_group_protected"],
      ["PaymentGroupNotFound", "fund-payment:errors.group_not_found"],
      ["DatabaseError", "fund-payment:errors.database_error"],
    ];
    for (const [code, key] of cases) {
      expect(formatManualManagementError({ code } as FundPaymentManualManagementError).key).toBe(
        key,
      );
    }
  });

  it("fpm-s5 says the total must be above 0", () => {
    expect(formatManualManagementError({ code: "TotalAmountNotPositive" }).key).toBe(
      "fund-payment:errors.total_not_positive",
    );
  });

  it("maps unreachable BC domain invariants to the generic unexpected key", () => {
    for (const code of ["FundIdEmpty", "ProcedureNotFound"] as const) {
      expect(formatManualManagementError({ code } as FundPaymentManualManagementError).key).toBe(
        "fund-payment:errors.unexpected",
      );
    }
  });
});

describe("paymentFieldErrorKeys (FPM-200, FPM-300A)", () => {
  it("places each refusal under its field", () => {
    expect(
      paymentFieldErrorKeys({
        code: "FundPaymentGroupInvalid",
        reasons: ["FundMissing", "DateInvalid", "NothingSelected"],
      }),
    ).toEqual({
      fund: "fund-payment:form.fund_required",
      paymentDate: "fund-payment:form.payment_date_invalid",
      procedures: "fund-payment:form.procedures_required",
    });
  });

  it("FPM-120: a procedure the group cannot hold shows under the procedures", () => {
    expect(
      paymentFieldErrorKeys({
        code: "FundPaymentGroupInvalid",
        reasons: ["DateMissing", "ProcedureRefused"],
      }),
    ).toEqual({
      paymentDate: "fund-payment:form.payment_date_required",
      procedures: "fund-payment:form.procedure_refused",
    });
  });

  it("names no field for another refusal", () => {
    expect(paymentFieldErrorKeys({ code: "GroupLocked" })).toBeNull();
  });
});
