import { describe, expect, it } from "vitest";
import type { SkipReason } from "@/bindings";
import fr from "@/i18n/locales/fr/excel-import.json";
import { formatSkipReason } from "./skipReasonPresenter";

describe("formatSkipReason", () => {
  it("maps param-carrying variants with their payloads", () => {
    expect(formatSkipReason({ code: "InsufficientColumns", needed: 4 })).toEqual({
      key: "excel-import:parsing_report.reasons.insufficient_columns",
      params: { needed: 4 },
    });
    expect(formatSkipReason({ code: "UnrecognizedDateFormat", value: "not-a-date" })).toEqual({
      key: "excel-import:parsing_report.reasons.unrecognized_date_format",
      params: { value: "not-a-date" },
    });
    expect(formatSkipReason({ code: "DayDoesNotExist", value: "31/11/2026" })).toEqual({
      key: "excel-import:parsing_report.reasons.day_does_not_exist",
      params: { value: "31/11/2026" },
    });
    expect(formatSkipReason({ code: "PatientNotFound", name: "Alice" })).toEqual({
      key: "excel-import:parsing_report.reasons.patient_not_found",
      params: { name: "Alice" },
    });
    expect(formatSkipReason({ code: "FundNotFound", identifier: "440" })).toEqual({
      key: "excel-import:parsing_report.reasons.fund_not_found",
      params: { identifier: "440" },
    });
    expect(formatSkipReason({ code: "InvalidAmount", value: "abc" })).toEqual({
      key: "excel-import:parsing_report.reasons.invalid_amount",
      params: { value: "abc" },
    });
    expect(formatSkipReason({ code: "InvalidProcedureDate", value: "31/12/2026" })).toEqual({
      key: "excel-import:parsing_report.reasons.invalid_procedure_date",
      params: { value: "31/12/2026" },
    });
    expect(formatSkipReason({ code: "InvalidConfirmedPaymentDate", value: "garbage" })).toEqual({
      key: "excel-import:parsing_report.reasons.invalid_confirmed_payment_date",
      params: { value: "garbage" },
    });
    expect(formatSkipReason({ code: "DateOutsideSheetMonth", date: "2026-02-15" })).toEqual({
      key: "excel-import:parsing_report.reasons.date_outside_sheet_month",
      params: { date: "2026-02-15" },
    });
  });

  it("EXI-S14, EXI-S16: a payment's date that cannot be read is called as everywhere else", () => {
    expect(fr.parsing_report.reasons.invalid_confirmed_payment_date).toBe(
      "Date de paiement invalide : « {{value}} »",
    );
  });

  it("maps the reasons #621 added (EXI-020, EXI-290)", () => {
    expect(formatSkipReason({ code: "MissingDate" })).toEqual({
      key: "excel-import:parsing_report.reasons.missing_date",
    });
    expect(formatSkipReason({ code: "UnmappedAmount", amount: 50000 })).toEqual({
      key: "excel-import:parsing_report.reasons.unmapped_amount",
    });
    expect(formatSkipReason({ code: "MonthBlocked", month: "2026-01" })).toEqual({
      key: "excel-import:parsing_report.reasons.month_blocked",
      params: { month: "2026-01" },
    });
    expect(formatSkipReason({ code: "PatientNotResolved" })).toEqual({
      key: "excel-import:parsing_report.reasons.patient_not_resolved",
    });
  });

  it("maps the reasons of a name several patients can have (EXI-033, EXI-083)", () => {
    expect(formatSkipReason({ code: "NameShared", name: "Claire" })).toEqual({
      key: "excel-import:parsing_report.reasons.name_shared",
      params: { name: "Claire" },
    });
    expect(formatSkipReason({ code: "SsnNotOnRecord", name: "Emma" })).toEqual({
      key: "excel-import:parsing_report.reasons.ssn_not_on_record",
      params: { name: "Emma" },
    });
  });

  it("maps unit variants to their bare keys", () => {
    const cases: Array<[SkipReason, string]> = [
      [{ code: "MissingPatientName" }, "excel-import:parsing_report.reasons.missing_patient_name"],
      [
        { code: "MissingFundIdentifier" },
        "excel-import:parsing_report.reasons.missing_fund_identifier",
      ],
      [{ code: "MissingFundName" }, "excel-import:parsing_report.reasons.missing_fund_name"],
      [{ code: "UnknownSheetName" }, "excel-import:parsing_report.reasons.unknown_sheet_name"],
    ];
    for (const [reason, key] of cases) {
      expect(formatSkipReason(reason)).toEqual({ key });
    }
  });
});
