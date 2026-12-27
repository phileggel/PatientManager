import { describe, expect, it } from "vitest";
import type { FundPaymentReconciliationError, ReportPdfError } from "@/bindings";
import en from "@/i18n/locales/en/fund-payment-match.json";
import fr from "@/i18n/locales/fr/fund-payment-match.json";
import {
  formatReconciliationError,
  formatReportPdfError,
  presentReconciliationErrorState,
} from "./errorPresenter";

describe("formatReconciliationError", () => {
  it("maps the remaining task guards to their specific keys", () => {
    const cases: Array<[FundPaymentReconciliationError["code"], string]> = [
      [
        "NoValidCandidatesAfterCorrections",
        "fund-payment-match:errors.no_valid_candidates_after_corrections",
      ],
      ["ProcedureNotFound", "fund-payment-match:errors.procedure_gone"],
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
      const name = key.replace("fund-payment-match:errors.", "");
      expect(en.errors, key).toHaveProperty(name);
      expect(fr.errors, key).toHaveProperty(name);
    }
  });

  it("PDM-105: names a line its procedures do not settle with one message", () => {
    for (const error of [
      { code: "LineAmountsDiffer" as const, line_index: 0 },
      { code: "MatchedProcedureDiffers" as const, procedure_id: "p" },
    ]) {
      expect(formatReconciliationError(error).key).toBe(
        "fund-payment-match:errors.line_not_settled",
      );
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
        error: { code: "PaymentAlreadyImported" },
      }),
    ).toEqual({ key: "fund-payment-match:errors.payment_already_imported" });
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

describe("formatReconciliationError — PDM-082 (ticket #424)", () => {
  it("names a disputed amount out of range with its own message", () => {
    expect(
      formatReconciliationError({ code: "DisputedAmountOutOfRange", procedure_id: "p-1" }).key,
    ).toBe("fund-payment-match:errors.disputed_amount_out_of_range");
  });
});

describe("a link the validation refuses (FPA-243, FPA-248)", () => {
  it.each([
    [{ code: "RefundSourceNotEligible", procedure_id: "p" }, "errors.refund_source_not_eligible"],
    [{ code: "PaymentAlreadyImported" }, "errors.payment_already_imported"],
    [{ code: "ProcedureLinkedTwice", procedure_id: "p" }, "errors.procedure_linked_twice"],
    [{ code: "RefundSourceLinkedTwice", procedure_id: "p" }, "errors.unexpected"],
    [{ code: "LinkedLineNotNegative" }, "errors.unexpected"],
  ] as const)("%o reads %s", (error, key) => {
    expect(formatReconciliationError(error)).toEqual({ key: `fund-payment-match:${key}` });
    const name = key.replace("errors.", "");
    expect(en.errors, key).toHaveProperty(name);
    expect(fr.errors, key).toHaveProperty(name);
  });
});
