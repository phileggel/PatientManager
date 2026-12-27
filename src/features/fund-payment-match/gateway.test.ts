import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ReportGenerationRequest } from "@/bindings";

// ---------------------------------------------------------------------------
// Mocks — must be declared before any import of the module under test
// ---------------------------------------------------------------------------

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

vi.mock("@/infra/logger", () => ({
  logger: { info: vi.fn(), error: vi.fn(), debug: vi.fn(), warn: vi.fn() },
}));

// ---------------------------------------------------------------------------
// Imports (after mocks so the mocked module factory runs first)
// ---------------------------------------------------------------------------

import { invoke } from "@tauri-apps/api/core";
import {
  checkDistribution,
  createFundPaymentWithAutoCorrections,
  exportAndOpenReportPdf,
  extractPdfText,
  getUnreconciledProceduresInRange,
  reconcileAndCreateCandidates,
} from "./gateway";

const mockInvoke = vi.mocked(invoke);

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

function makeRequest(): ReportGenerationRequest {
  return {
    title: "Reconciliation Report",
    continuation_title: "Reconciliation Report (continued)",
    header_lines: [
      "Period: 2025-04-01 – 2025-04-30",
      "Generated: 2025-05-07 14:32",
      "Source PDF: remise-2025-04.pdf",
    ],
    unreconciled: {
      type: "Empty",
      data: {
        heading: "Unreconciled procedures",
        empty_message: "All procedures in the period have been reconciled.",
      },
    },
    correction_section_heading: "Corrections applied",
    correction_groups: [],
    left_out_section: null,
    reading_warnings_section: null,
    page_label: "Page",
  };
}

// ---------------------------------------------------------------------------
// exportAndOpenReportPdf
// ---------------------------------------------------------------------------

describe("fund-payment-match gateway — exportAndOpenReportPdf", () => {
  const filename = "fund_reconciliation_report_2025-04.pdf";

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("happy path: invokes the command and returns { success: true, data: path }", async () => {
    const savedPath = "/home/phil/Downloads/fund_reconciliation_report_2025-04.pdf";
    mockInvoke.mockResolvedValue(savedPath);

    const request = makeRequest();
    const result = await exportAndOpenReportPdf(request, filename);

    expect(result).toEqual({ success: true, data: savedPath });
    expect(mockInvoke).toHaveBeenCalledWith(
      "export_and_open_fund_reconciliation_report_pdf",
      {
        request,
        filename,
      },
      undefined,
    );
  });

  it("error path: backend returns WriteFailed → { success: false, error }", async () => {
    mockInvoke.mockRejectedValue({ code: "WriteFailed" });

    const result = await exportAndOpenReportPdf(makeRequest(), filename);

    expect(result).toEqual({ success: false, error: { code: "WriteFailed" } });
  });

  it("error path: backend returns OpenFailed → { success: false, error }", async () => {
    mockInvoke.mockRejectedValue({ code: "OpenFailed" });

    const result = await exportAndOpenReportPdf(makeRequest(), filename);

    expect(result).toEqual({ success: false, error: { code: "OpenFailed" } });
  });

  it("error path: backend returns InvalidRequest for a bad filename → { success: false, error }", async () => {
    mockInvoke.mockRejectedValue({ code: "InvalidRequest" });

    const result = await exportAndOpenReportPdf(makeRequest(), "bad/name.pdf");

    expect(result).toEqual({ success: false, error: { code: "InvalidRequest" } });
  });
});

// ---------------------------------------------------------------------------
// Typed ServiceResult pass-through (F27 — migrated commands do NOT throw)
// ---------------------------------------------------------------------------

describe("fund-payment-match gateway — typed ServiceResult pass-through", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("extractPdfText ok → { success: true, data }", async () => {
    mockInvoke.mockResolvedValue("PDF text content");

    const result = await extractPdfText("/home/user/doc.pdf");

    expect(result).toEqual({ success: true, data: "PDF text content" });
  });

  it("extractPdfText typed error → { success: false, error } (not thrown)", async () => {
    mockInvoke.mockRejectedValue({ code: "PdfPathRejected" });

    const result = await extractPdfText("/bad/path.pdf");

    expect(result).toEqual({ success: false, error: { code: "PdfPathRejected" } });
  });

  it("reconcileAndCreateCandidates ok / error", async () => {
    const data = { candidates: [], reconciliation: { matches: [] }, already_imported: false };
    mockInvoke.mockResolvedValueOnce(data);
    // biome-ignore lint/suspicious/noExplicitAny: minimal test fixture
    expect(await reconcileAndCreateCandidates({} as any)).toEqual({ success: true, data });

    mockInvoke.mockRejectedValueOnce({ code: "DatabaseError" });
    // biome-ignore lint/suspicious/noExplicitAny: minimal test fixture
    expect(await reconcileAndCreateCandidates({} as any)).toEqual({
      success: false,
      error: { code: "DatabaseError" },
    });
  });

  it("checkDistribution ok / error", async () => {
    const shares = [{ procedure_id: "p1", amount: 30_000, choice: null }];
    mockInvoke.mockResolvedValueOnce(false);
    expect(await checkDistribution(30_000, shares)).toEqual({ success: true, data: false });
    expect(mockInvoke).toHaveBeenLastCalledWith(
      "check_distribution",
      { lineAmount: 30_000, shares },
      undefined,
    );

    mockInvoke.mockRejectedValueOnce({ code: "ProcedureNotFound", procedure_id: "p1" });
    expect(await checkDistribution(30_000, shares)).toEqual({
      success: false,
      error: { code: "ProcedureNotFound", procedure_id: "p1" },
    });
  });

  it("createFundPaymentWithAutoCorrections ok / error", async () => {
    const request = { candidates: [], auto_corrections: [] };
    mockInvoke.mockResolvedValueOnce([]);
    expect(await createFundPaymentWithAutoCorrections(request)).toEqual({
      success: true,
      data: [],
    });

    mockInvoke.mockRejectedValueOnce({ code: "PaymentAlreadyImported" });
    expect(await createFundPaymentWithAutoCorrections(request)).toEqual({
      success: false,
      error: { code: "PaymentAlreadyImported" },
    });
  });

  it("getUnreconciledProceduresInRange ok / error", async () => {
    const report = { procedures: [], total_amount: 0 };
    mockInvoke.mockResolvedValueOnce(report);
    expect(await getUnreconciledProceduresInRange("2026-01-01", "2026-01-31")).toEqual({
      success: true,
      data: report,
    });

    mockInvoke.mockRejectedValueOnce({ code: "InvalidDateRange" });
    expect(await getUnreconciledProceduresInRange("bad", "2026-01-31")).toEqual({
      success: false,
      error: { code: "InvalidDateRange" },
    });
  });
});
