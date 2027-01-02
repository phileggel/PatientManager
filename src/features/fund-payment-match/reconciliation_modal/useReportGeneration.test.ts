/**
 * useReportGeneration hook tests — direct export flow.
 *
 * The hook calls gateway.exportAndOpenReportPdf, which renders the PDF,
 * writes it to the user's Downloads directory under a locale-aware
 * filename, and opens it in the system default PDF viewer.
 * Failures surface as an error toast (FPR-014).
 */
import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AutoCorrection, ReconcileAndCandidatesResponse, ReportPdfError } from "@/bindings";
import type { ServiceResult } from "@/types/api";
import {
  mockReportPeriod,
  mockSourceFileName,
  mockUnreconciledReport,
} from "../shared/__fixtures__/reportFixtures";

// ---------------------------------------------------------------------------
// Mocks
// ---------------------------------------------------------------------------

vi.mock("../gateway", () => ({
  exportAndOpenReportPdf: vi.fn(),
  extractPdfText: vi.fn(),
  parsePdfText: vi.fn(),
  reconcileAndCreateCandidates: vi.fn(),
  createFundPaymentWithAutoCorrections: vi.fn(),
  getUnreconciledProceduresInRange: vi.fn(),
}));

const mockToastShow = vi.hoisted(() => vi.fn());

vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: mockToastShow, subscribe: vi.fn(() => vi.fn()) },
}));

vi.mock("@/infra/logger", () => ({
  logger: { info: vi.fn(), error: vi.fn(), debug: vi.fn(), warn: vi.fn() },
}));

// The hook's filename builder pulls `modal.report.filename.stem` from i18n.
// Returning a deterministic stem per language keeps the assertions readable
// without coupling the test to the real translation files.
const STEM_BY_LANG: Record<string, string> = {
  fr: "rapport_rapprochement_caisse",
  en: "fund_reconciliation_report",
};

let currentLang = "fr";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (k: string, opts?: Record<string, unknown>) => {
      if (k === "modal.report.filename.stem") return STEM_BY_LANG[currentLang] ?? k;
      if (k === "modal.report.export_success" && opts && "filename" in opts) {
        return `saved:${String(opts.filename)}`;
      }
      return k;
    },
    i18n: { language: currentLang },
  }),
}));

vi.mock("i18next", () => ({
  default: {
    get language() {
      return currentLang;
    },
    t: (k: string) => k,
  },
}));

// ---------------------------------------------------------------------------
// Imports (after mocks)
// ---------------------------------------------------------------------------

import { logger } from "@/infra/logger";
import * as gateway from "../gateway";
import { useReportGeneration } from "./useReportGeneration";

const mockExportAndOpen = vi.mocked(gateway.exportAndOpenReportPdf);

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const mockReconciliationData: ReconcileAndCandidatesResponse = {
  candidates: [],
  recap: { procedure_count: 0, total_amount: 0, payments: [] },
  issue_count: 0,
  blocking_issue_count: 0,
  pdf_date_range: null,
  reconciliation: { matches: [] },
  already_imported: false,
  already_imported_groups: [],
  left_out_groups: [],
  unread_groups: [],
};

const baseArgs = {
  filePath: `/tmp/${mockSourceFileName}`,
  reportDateRange: { start: mockReportPeriod.start, end: mockReportPeriod.end },
  unreconciledReport: mockUnreconciledReport,
  autoCorrections: new Map<string, AutoCorrection>(),
  reconciliationData: mockReconciliationData,
  fundIdToLabel: new Map<string, string>(),
  readingWarnings: null,
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

describe("useReportGeneration", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    currentLang = "fr";
  });

  // ── FPR-011: handleReport calls the gateway exactly once ─────────────────

  it("handleReport calls gateway.exportAndOpenReportPdf exactly once (FPR-011)", async () => {
    mockExportAndOpen.mockResolvedValue({
      success: true,
      data: "/home/phil/Downloads/rapport_rapprochement_caisse_2026-04.pdf",
    });

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    expect(mockExportAndOpen).toHaveBeenCalledTimes(1);
  });

  // ── FPR-011, FPR-013, ADR-006: request payload shape ─────────────────────

  it("dispatched request has non-empty string fields and pre-joined rows (FPR-011, FPR-013, ADR-006)", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/file.pdf" });

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    const [request] = mockExportAndOpen.mock.calls[0]!;
    expect(typeof request.title).toBe("string");
    expect(request.title.length).toBeGreaterThan(0);
    expect(typeof request.page_label).toBe("string");
    expect(typeof request.continuation_title).toBe("string");
    expect(Array.isArray(request.header_lines)).toBe(true);
    expect(request.header_lines.length).toBeGreaterThan(0);
    expect(request.unreconciled.type).toBe("Rows");
  });

  it("unreconciled rows variant carries all input rows", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/file.pdf" });

    const args = { ...baseArgs, unreconciledReport: mockUnreconciledReport };
    const { result } = renderHook(() => useReportGeneration(args));

    await act(async () => {
      await result.current.handleReport();
    });

    const [request] = mockExportAndOpen.mock.calls[0]!;
    expect(request.unreconciled.type).toBe("Rows");
    if (request.unreconciled.type === "Rows") {
      expect(request.unreconciled.data.rows.length).toBe(mockUnreconciledReport.procedures.length);
    }
  });

  it("empty unreconciledReport → request carries unreconciled.type === 'Empty' (FPR-032)", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/file.pdf" });

    const args = { ...baseArgs, unreconciledReport: { procedures: [], total_amount: 0 } };
    const { result } = renderHook(() => useReportGeneration(args));

    await act(async () => {
      await result.current.handleReport();
    });

    const [request] = mockExportAndOpen.mock.calls[0]!;
    expect(request.unreconciled.type).toBe("Empty");
  });

  it("empty autoCorrections Map → request.correction_groups is [] (FPR-040)", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/file.pdf" });

    const args = { ...baseArgs, autoCorrections: new Map<string, AutoCorrection>() };
    const { result } = renderHook(() => useReportGeneration(args));

    await act(async () => {
      await result.current.handleReport();
    });

    const [request] = mockExportAndOpen.mock.calls[0]!;
    expect(request.correction_groups).toEqual([]);
  });

  it("FPA-053: a payment already imported is listed nowhere in the report", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/file.pdf" });
    const withImported = {
      ...baseArgs,
      reconciliationData: {
        ...mockReconciliationData,
        already_imported_groups: [
          { fund_label: "IMPORTEDMARK", payment_date: "2026-03-12", total_amount: 412300 },
        ],
      },
    };

    const { result } = renderHook(() => useReportGeneration(withImported));
    await act(async () => {
      await result.current.handleReport();
    });

    const [request] = mockExportAndOpen.mock.calls[0]!;
    expect(request.left_out_section).toBeNull();
    expect(JSON.stringify(request)).not.toContain("IMPORTEDMARK");
  });

  it("ticket #595: the groups left out reach the request as Section 3 (FPR-050, FPR-051)", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/file.pdf" });
    const withLeftOut = {
      ...baseArgs,
      reconciliationData: {
        ...mockReconciliationData,
        left_out_groups: [
          { fund_label: "CPAM 75", payment_date: "2026-03-12", total_amount: -76800 },
        ],
      },
    };

    const { result } = renderHook(() => useReportGeneration(withLeftOut));
    await act(async () => {
      await result.current.handleReport();
    });
    const { result: none } = renderHook(() => useReportGeneration(baseArgs));
    await act(async () => {
      await none.current.handleReport();
    });

    const [request] = mockExportAndOpen.mock.calls[0]!;
    expect(request.left_out_section?.rows).toHaveLength(1);
    expect(request.left_out_section?.rows[0]).toContain("CPAM 75");
    const [requestWithout] = mockExportAndOpen.mock.calls[1]!;
    expect(requestWithout.left_out_section).toBeNull();
  });

  it("FPR-063: the groups that could not be read reach the request in Section 4", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/x.pdf" });
    const withUnread = {
      ...baseArgs,
      reconciliationData: {
        ...mockReconciliationData,
        unread_groups: [
          { fund_label: "Mutuelle générale", payment_date: "2026-05-02", total_amount: 60000 },
        ],
      },
    };

    const { result } = renderHook(() => useReportGeneration(withUnread));
    await act(async () => {
      await result.current.handleReport();
    });

    const [request] = mockExportAndOpen.mock.calls[0]!;
    expect(request.reading_warnings_section?.rows).toHaveLength(2);
    expect(request.left_out_section).toBeNull();
  });

  it("test_662_fpr_060_the_reading_warnings_reach_the_request_as_section_4", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/x.pdf" });
    const readingWarnings = {
      mismatched: [
        { fundLabel: "MGEN 075", paymentDate: "2026-04-14", statedTotal: 184500, linesSum: 161500 },
      ],
      unparsedCount: 1,
      samples: ["??? 931"],
    };

    const argsWithWarnings = { ...baseArgs, readingWarnings };
    const { result } = renderHook(() => useReportGeneration(argsWithWarnings));
    await act(async () => {
      await result.current.handleReport();
    });

    const [request] = mockExportAndOpen.mock.calls[0]!;
    expect(request.reading_warnings_section?.rows).toHaveLength(3);
    expect(request.reading_warnings_section?.rows[0]).toBe("print.section4.mismatched_row");
    expect(request.reading_warnings_section?.rows[2]).toBe("??? 931");
  });

  // ── Locale-aware filename construction ───────────────────────────────────

  it("French locale → filename uses rapport_rapprochement_caisse stem and end-month tag", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/x.pdf" });
    currentLang = "fr";

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    const [, filename] = mockExportAndOpen.mock.calls[0]!;
    expect(filename).toBe(`rapport_rapprochement_caisse_${mockReportPeriod.end.slice(0, 7)}.pdf`);
  });

  it("English locale → filename uses fund_reconciliation_report stem and end-month tag", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/x.pdf" });
    currentLang = "en";

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    const [, filename] = mockExportAndOpen.mock.calls[0]!;
    expect(filename).toBe(`fund_reconciliation_report_${mockReportPeriod.end.slice(0, 7)}.pdf`);
  });

  it("filename month tag is taken from the period end date, not the start", async () => {
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/home/phil/Downloads/x.pdf" });

    const args = {
      ...baseArgs,
      reportDateRange: { start: "2026-04-28", end: "2026-05-03" },
    };
    const { result } = renderHook(() => useReportGeneration(args));

    await act(async () => {
      await result.current.handleReport();
    });

    const [, filename] = mockExportAndOpen.mock.calls[0]!;
    expect(filename).toBe("rapport_rapprochement_caisse_2026-05.pdf");
  });

  // ── FPR-019: isGenerating flips true → false ─────────────────────────────

  it("isGenerating is true while awaiting the gateway and false after it resolves (FPR-019)", async () => {
    let resolveGenerate!: (v: ServiceResult<string, ReportPdfError>) => void;
    mockExportAndOpen.mockReturnValue(
      new Promise<ServiceResult<string, ReportPdfError>>((r) => {
        resolveGenerate = r;
      }),
    );

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    expect(result.current.isGenerating).toBe(false);

    act(() => {
      void result.current.handleReport();
    });

    await waitFor(() => {
      expect(result.current.isGenerating).toBe(true);
    });

    await act(async () => {
      resolveGenerate({ success: true, data: "/home/phil/Downloads/x.pdf" });
    });

    await waitFor(() => {
      expect(result.current.isGenerating).toBe(false);
    });
  });

  it("duplicate call guard: second handleReport call while isGenerating=true does not call gateway again (FPR-019)", async () => {
    let resolveFirst!: (v: ServiceResult<string, ReportPdfError>) => void;
    mockExportAndOpen.mockReturnValue(
      new Promise<ServiceResult<string, ReportPdfError>>((r) => {
        resolveFirst = r;
      }),
    );

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    act(() => {
      void result.current.handleReport();
    });

    await waitFor(() => {
      expect(result.current.isGenerating).toBe(true);
    });

    await act(async () => {
      await result.current.handleReport();
    });

    expect(mockExportAndOpen).toHaveBeenCalledTimes(1);

    await act(async () => {
      resolveFirst({ success: true, data: "/home/phil/Downloads/x.pdf" });
    });
  });

  // ── FPR-015: success toast with saved filename ───────────────────────────

  it("success: shows success toast with the saved filename (FPR-015)", async () => {
    const savedPath = "/home/phil/Downloads/rapport_rapprochement_caisse_2026-04.pdf";
    mockExportAndOpen.mockResolvedValue({ success: true, data: savedPath });

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    expect(mockToastShow).toHaveBeenCalledWith(
      "success",
      "saved:rapport_rapprochement_caisse_2026-04.pdf",
    );
  });

  it("success toast uses the path leaf (handles backend collision suffix)", async () => {
    mockExportAndOpen.mockResolvedValue({
      success: true,
      data: "/home/phil/Downloads/rapport_rapprochement_caisse_2026-04 (3).pdf",
    });

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    expect(mockToastShow).toHaveBeenCalledWith(
      "success",
      "saved:rapport_rapprochement_caisse_2026-04 (3).pdf",
    );
  });

  // ── FPR-014: failures surface as a toast and reset the busy flag ─────────

  it("error: gateway returns a typed error → error toast is shown (FPR-014)", async () => {
    mockExportAndOpen.mockResolvedValue({ success: false, error: { code: "WriteFailed" } });

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    expect(mockToastShow).toHaveBeenCalledWith(
      "error",
      "fund-payment-match:modal.report.error.export_failed",
    );
  });

  it("error: logger.error is called once when gateway returns an error (FPR-014)", async () => {
    mockExportAndOpen.mockResolvedValue({ success: false, error: { code: "OpenFailed" } });

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    expect(vi.mocked(logger.error)).toHaveBeenCalledTimes(1);
  });

  it("error: isGenerating returns to false after a failure so the user can retry (FPR-014, FPR-019)", async () => {
    mockExportAndOpen.mockResolvedValue({ success: false, error: { code: "PdfGenerationFailed" } });

    const { result } = renderHook(() => useReportGeneration(baseArgs));

    await act(async () => {
      await result.current.handleReport();
    });

    expect(result.current.isGenerating).toBe(false);
  });

  // ── Guard rails ───────────────────────────────────────────────────────────

  it("guard: handleReport is a no-op when reportDateRange is null (no exporter call, no toast)", async () => {
    const args = { ...baseArgs, reportDateRange: null };
    const { result } = renderHook(() => useReportGeneration(args));

    await act(async () => {
      await result.current.handleReport();
    });

    expect(mockExportAndOpen).not.toHaveBeenCalled();
    expect(mockToastShow).not.toHaveBeenCalled();
  });

  it("guard: handleReport is a no-op when unreconciledReport is null", async () => {
    const args = { ...baseArgs, unreconciledReport: null };
    const { result } = renderHook(() => useReportGeneration(args));

    await act(async () => {
      await result.current.handleReport();
    });

    expect(mockExportAndOpen).not.toHaveBeenCalled();
    expect(mockToastShow).not.toHaveBeenCalled();
  });
});

// ── FPR-020, FPR-021: the header and the amounts, by value, in each language ──

describe("useReportGeneration — header and formats by locale (FPR-020, FPR-021)", () => {
  // Pinned so the generation date is known (TE-7).
  const NOW = new Date(2026, 4, 3, 9, 30);

  beforeEach(() => {
    vi.clearAllMocks();
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
    mockExportAndOpen.mockResolvedValue({ success: true, data: "/tmp/report.pdf" });
  });

  afterEach(() => {
    vi.useRealTimers();
    currentLang = "fr";
  });

  const sentRequest = async () => {
    const { result } = renderHook(() => useReportGeneration(baseArgs));
    await act(async () => {
      await result.current.handleReport();
    });
    return mockExportAndOpen.mock.calls[0]![0];
  };

  it.each([
    {
      lang: "fr",
      period: "01/04/2026 – 30/04/2026",
      generated: new Intl.DateTimeFormat("fr", { dateStyle: "long", timeStyle: "short" }).format(
        NOW,
      ),
    },
    {
      lang: "en",
      period: "04/01/2026 – 04/30/2026",
      generated: new Intl.DateTimeFormat("en", { dateStyle: "long", timeStyle: "short" }).format(
        NOW,
      ),
    },
  ])(
    "header lines in $lang: period, generation date, file name",
    async ({ lang, period, generated }) => {
      currentLang = lang;

      const request = await sentRequest();

      expect(request.header_lines).toEqual([
        `print.header.period : ${period}`,
        `print.header.generated : ${generated}`,
        `print.header.file_name : ${mockSourceFileName}`,
      ]);
    },
  );

  it.each([
    { lang: "fr", amount: /^85,00\s€$/ },
    { lang: "en", amount: /^€85\.00$/ },
  ])("amounts are formatted in $lang", async ({ lang, amount }) => {
    currentLang = lang;

    const request = await sentRequest();

    if (request.unreconciled.type !== "Rows") throw new Error("expected rows");
    expect(request.unreconciled.data.rows[0]!.amount).toMatch(amount);
  });
});
