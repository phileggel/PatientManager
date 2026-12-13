import { describe, expect, it } from "vitest";
import type { FundPaymentReconciliationError, ReportPdfError } from "@/bindings";
import {
  formatReconciliationError,
  formatReportPdfError,
  presentReconciliationErrorState,
} from "./errorPresenter";

describe("formatReconciliationError", () => {
  it("maps AllDuplicates to the already_imported key with the count param", () => {
    expect(formatReconciliationError({ code: "AllDuplicates", count: 3 })).toEqual({
      key: "fund-payment-match:errors.already_imported",
      params: { count: 3 },
    });
  });

  it("maps the remaining task guards to their specific keys", () => {
    const cases: Array<[FundPaymentReconciliationError["code"], string]> = [
      ["NoValidCandidates", "fund-payment-match:errors.no_valid_candidates"],
      [
        "NoValidCandidatesAfterCorrections",
        "fund-payment-match:errors.no_valid_candidates_after_corrections",
      ],
      ["InvalidDateRange", "fund-payment-match:errors.invalid_date_range"],
      ["PdfPathRejected", "fund-payment-match:errors.pdf_path_rejected"],
      ["PdfExtractionFailed", "fund-payment-match:errors.pdf_extraction_failed"],
      ["PdfHasNoText", "fund-payment-match:errors.pdf_has_no_text"],
      ["TotalAmountNotPositive", "fund-payment-match:errors.group_total_not_positive"],
      ["PdfHasNoLine", "fund-payment-match:errors.no_valid_candidates"],
      ["SplitInvalid", "fund-payment-match:errors.split_invalid"],
    ];
    for (const [code, key] of cases) {
      expect(formatReconciliationError({ code } as FundPaymentReconciliationError).key).toBe(key);
    }
  });

  it("maps the shared infra catch-all to database_error", () => {
    expect(formatReconciliationError({ code: "DatabaseError" }).key).toBe(
      "fund-payment-match:errors.database_error",
    );
  });

  it("maps unreachable BC domain invariants to the generic unexpected key", () => {
    expect(
      formatReconciliationError({ code: "InvalidSsn" } as FundPaymentReconciliationError).key,
    ).toBe("fund-payment-match:errors.unexpected");
    expect(
      formatReconciliationError({
        code: "ProcedureNotFound",
        procedure_id: "p-1",
      } as FundPaymentReconciliationError).key,
    ).toBe("fund-payment-match:errors.unexpected");
    expect(
      formatReconciliationError({ code: "DisputedAmountCorrected", procedure_id: "p-1" }).key,
    ).toBe("fund-payment-match:errors.unexpected");
    expect(
      formatReconciliationError({
        code: "FundIdEmpty",
      } as FundPaymentReconciliationError).key,
    ).toBe("fund-payment-match:errors.unexpected");
  });
});

describe("presentReconciliationErrorState", () => {
  it("delegates a typed error to formatReconciliationError", () => {
    expect(
      presentReconciliationErrorState({
        kind: "typed",
        error: { code: "AllDuplicates", count: 2 },
      }),
    ).toEqual({ key: "fund-payment-match:errors.already_imported", params: { count: 2 } });
  });

  it("maps the unexpected case to the generic unknown key", () => {
    expect(presentReconciliationErrorState({ kind: "unexpected" })).toEqual({
      key: "fund-payment-match:modal.error.unknown",
    });
  });
});

describe("formatReportPdfError", () => {
  it("maps every ReportPdfError code to the single export-failed key", () => {
    const codes: Array<ReportPdfError["code"]> = [
      "InvalidRequest",
      "PdfGenerationFailed",
      "WriteFailed",
      "OpenFailed",
    ];
    for (const code of codes) {
      expect(formatReportPdfError({ code }).key).toBe(
        "fund-payment-match:modal.report.error.export_failed",
      );
    }
  });
});

describe("formatReconciliationError — FPA-212A (ticket #424)", () => {
  it("names a disputed amount out of range with its own message", () => {
    expect(
      formatReconciliationError({ code: "DisputedAmountOutOfRange", procedure_id: "p-1" }).key,
    ).toBe("fund-payment-match:errors.disputed_amount_out_of_range");
  });
});

describe("a link the validation refuses (FPA-243)", () => {
  it.each([
    [{ code: "RefundSourceNotEligible", procedure_id: "p" }, "errors.refund_source_not_eligible"],
    [{ code: "LinkedLineInNoGroup" }, "errors.linked_line_in_no_group"],
    [{ code: "RefundSourceLinkedTwice", procedure_id: "p" }, "errors.unexpected"],
    [{ code: "LinkedLineNotNegative" }, "errors.unexpected"],
  ] as const)("%o reads %s", (error, key) => {
    expect(formatReconciliationError(error)).toEqual({ key: `fund-payment-match:${key}` });
  });
});
