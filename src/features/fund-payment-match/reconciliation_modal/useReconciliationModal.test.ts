import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AutoCorrection, ReconciliationMatch } from "@/bindings";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import { NO_SOURCES, takenBackIssue } from "../shared/__fixtures__/refundSources";
import { useReconciliationModal } from "./useReconciliationModal";

vi.mock("../gateway", () => ({
  extractPdfText: vi.fn(),
  parsePdfText: vi.fn(),
  reconcileAndCreateCandidates: vi.fn(),
  createFundPaymentWithAutoCorrections: vi.fn(),
  getUnreconciledProceduresInRange: vi.fn(),
  checkDistribution: vi.fn(),
}));

import * as gateway from "../gateway";

const mockExtract = vi.mocked(gateway.extractPdfText);
const mockParse = vi.mocked(gateway.parsePdfText);
const mockReconcile = vi.mocked(gateway.reconcileAndCreateCandidates);

// A PDF with 1 group and 1 line
const PDF_WITH_LINE = {
  groups: [
    {
      fund_label: "CPAM",
      fund_full_name: "CPAM France",
      payment_date: "2026-03-10",
      total_amount: 50000,
      is_read: true,
      is_total_valid: true,
      lines_total: 50000,
      lines: [
        {
          line_index: 0,
          payment_date: "2026-03-10",
          invoice_number: "123",
          fund_name: "CPAM",
          patient_name: "DUPONT",
          ssn: "123",
          nature: "SF",
          procedure_start_date: "2026-02-28",
          procedure_end_date: "2026-02-28",
          is_period: false,
          amount: 50000,
        },
      ],
    },
  ],
  unparsed_line_count: 0,
  unparsed_lines: [],
  unclosed_dates: null,
};

// A PDF with no groups: it covers no date
const PDF_NO_LINES = {
  groups: [],
  unparsed_line_count: 0,
  unparsed_lines: [],
  unclosed_dates: null,
};

// reconciliationData with a FundMismatch anomaly — totalAnomalies=1, canValidate=false initially
const RECONCILE_WITH_ANOMALY = {
  candidates: [
    {
      fund_label: "CPAM",
      payment_date: "2026-03-10",
      total_amount: 50000,
      matched_amount: 0,
      is_fully_covered: false,
      lines: [],
      recorded_for_others: [],
    },
  ],
  already_imported_groups: [],
  left_out_groups: [],
  unread_groups: [],
  recap: { procedure_count: 0, total_amount: 0, payments: [] },
  issue_count: 1,
  blocking_issue_count: 0,
  pdf_date_range: { start: "2026-02-28", end: "2026-02-28" },
  reconciliation: {
    matches: [
      {
        type: "SingleMatchIssue",
        data: {
          pdf_line: {
            line_index: 0,
            payment_date: "2026-03-10",
            invoice_number: "123",
            fund_name: "CPAM",
            patient_name: "DUPONT",
            ssn: "123",
            nature: "SF",
            procedure_start_date: "2026-02-28",
            procedure_end_date: "2026-02-28",
            is_period: false,
            amount: 50000,
          },
          db_match: {
            procedure_id: "proc-1",
            procedure_date: "2026-02-28",
            fund_id: "fund-1",
            amount: 50000,
            anomalies: ["FundMismatch"],
          },
        },
      },
    ],
  },
};

// reconciliationData with no anomalies — totalAnomalies=0, canValidate=true immediately
const RECONCILE_NO_ANOMALIES = {
  candidates: [
    {
      fund_label: "CPAM",
      payment_date: "2026-03-10",
      total_amount: 50000,
      matched_amount: 0,
      is_fully_covered: false,
      lines: [],
      recorded_for_others: [],
    },
  ],
  already_imported_groups: [],
  left_out_groups: [],
  unread_groups: [],
  recap: { procedure_count: 0, total_amount: 0, payments: [] },
  issue_count: 0,
  blocking_issue_count: 0,
  pdf_date_range: { start: "2026-02-28", end: "2026-02-28" },
  reconciliation: { matches: [] },
};

describe("useReconciliationModal — direct state setters", () => {
  const onClose = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    mockExtract.mockResolvedValue({ success: true, data: "PDF text" });
    // biome-ignore lint/suspicious/noExplicitAny: test fixture
    mockParse.mockResolvedValue(PDF_WITH_LINE as any);
    // Use an anomaly so totalAnomalies=1 → canValidate=false (Validate stays disabled)
    // biome-ignore lint/suspicious/noExplicitAny: test fixture — ReconciliationMatch is a discriminated union that TypeScript widens
    mockReconcile.mockResolvedValue({ success: true, data: RECONCILE_WITH_ANOMALY } as any);
  });

  it("handleAcceptCorrection adds key to acceptedKeys and stores the correction", async () => {
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", onClose));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    const correction: AutoCorrection = {
      FundMismatch: { procedure_id: "proc-1", pdf_fund_label: "CPAM" },
    };
    act(() => result.current.handleAcceptCorrection("FundMismatch-proc-1", correction));

    expect(result.current.acceptedKeys.has("FundMismatch-proc-1")).toBe(true);
    expect(result.current.autoCorrections.get("FundMismatch-proc-1")).toEqual(correction);
  });

  // Ticket #422 (PDM-034): an amount typed below the billed one waits for the user's choice.
  it("handleStageCorrection stores the correction without accepting it", async () => {
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", onClose));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    const accepted: AutoCorrection = {
      AmountMismatch: { procedure_id: "proc-1", pdf_amount: 45000 },
    };
    const typed: AutoCorrection = { AmountMismatch: { procedure_id: "proc-1", pdf_amount: 30000 } };
    act(() => result.current.handleAcceptCorrection("AmountMismatch-proc-1", accepted));
    act(() => result.current.handleStageCorrection("AmountMismatch-proc-1", typed));

    expect(result.current.acceptedKeys.has("AmountMismatch-proc-1")).toBe(false);
    expect(result.current.autoCorrections.get("AmountMismatch-proc-1")).toEqual(typed);
  });

  it("handleReportResolvedCount updates resolvedCount", async () => {
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", onClose));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.handleReportResolvedCount(2));

    expect(result.current.resolvedCount).toBe(2);
  });

  it("handleAutoCorrectAll builds FundMismatch correction for SingleMatchIssue anomaly", async () => {
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", onClose));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.handleAutoCorrectAll());

    const key = "FundMismatch-proc-1";
    expect(result.current.acceptedKeys.has(key)).toBe(true);
    expect(result.current.autoCorrections.get(key)).toEqual({
      FundMismatch: { procedure_id: "proc-1", pdf_fund_label: "CPAM" },
    });
  });
});

describe("useReconciliationModal — validating a PDF that covers no date closes the window", () => {
  it("calls onClose when the backend answers no date range", async () => {
    const onClose = vi.fn();
    vi.mocked(gateway.extractPdfText).mockResolvedValue({ success: true, data: "text" });
    // biome-ignore lint/suspicious/noExplicitAny: test fixture
    vi.mocked(gateway.parsePdfText).mockResolvedValue(PDF_NO_LINES as any);
    // biome-ignore lint/suspicious/noExplicitAny: test fixture cast
    vi.mocked(gateway.reconcileAndCreateCandidates).mockResolvedValue({
      success: true,
      data: { ...RECONCILE_NO_ANOMALIES, pdf_date_range: null },
    } as any);
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: true,
      data: [],
    });

    const { result } = renderHook(() => useReconciliationModal("/test.pdf", onClose));

    // PDM-063 — validation is explicit; trigger it once the data has loaded.
    await waitFor(() => expect(result.current.canValidate).toBe(true));
    await act(async () => {
      await result.current.handleValidate();
    });

    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(gateway.createFundPaymentWithAutoCorrections).toHaveBeenCalled();
    // getUnreconciledProceduresInRange must NOT be called (no date range available)
    expect(gateway.getUnreconciledProceduresInRange).not.toHaveBeenCalled();
  });
});

describe("useReconciliationModal — a statement imported in part", () => {
  it("asks the report for the dates the backend answers, and warns of the payment already imported (FPA-053)", async () => {
    const imported = PDF_WITH_LINE.groups.map((group) => ({
      ...group,
      payment_date: "2026-01-20",
      is_read: true,
      is_total_valid: false,
      lines_total: 49000,
      lines: group.lines.map((line) => ({
        ...line,
        line_index: 1,
        procedure_start_date: "2026-01-12",
        procedure_end_date: "2026-01-12",
      })),
    }));
    mockExtract.mockResolvedValue({ success: true, data: "text" });
    mockParse.mockResolvedValue({
      ...PDF_WITH_LINE,
      groups: [...imported, ...PDF_WITH_LINE.groups],
    });
    mockReconcile.mockResolvedValue({
      success: true,
      data: {
        ...RECONCILE_NO_ANOMALIES,
        already_imported: false,
        pdf_date_range: { start: "2026-01-12", end: "2026-02-28" },
        already_imported_groups: [
          { fund_label: "CPAM", payment_date: "2026-01-20", total_amount: 50000 },
        ],
      },
    });
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: true,
      data: [],
    });
    vi.mocked(gateway.getUnreconciledProceduresInRange).mockResolvedValue({
      success: true,
      data: { procedures: [], total_amount: 0 },
    });

    const onClose = vi.fn();
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", onClose));
    await waitFor(() => expect(result.current.canValidate).toBe(true));
    await act(async () => {
      await result.current.handleValidate();
    });

    expect(result.current.reportDateRange).toEqual({ start: "2026-01-12", end: "2026-02-28" });
    expect(result.current.readingWarnings?.mismatched.map((g) => g.paymentDate)).toEqual([
      "2026-01-20",
    ]);
  });
});

describe("useReconciliationModal — an amount held until its choice (PDM-034)", () => {
  it("is not sent as a correction while no choice is made", async () => {
    mockExtract.mockResolvedValue({ success: true, data: "text" });
    mockParse.mockResolvedValue(PDF_WITH_LINE);
    mockReconcile.mockResolvedValue({
      success: true,
      data: { ...RECONCILE_NO_ANOMALIES, already_imported: false },
    });
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: false,
      error: { code: "LineAmountsDiffer", line_index: 0 },
    });
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", vi.fn()));
    await waitFor(() => expect(result.current.canValidate).toBe(true));
    const amount = (procedure_id: string) => ({ AmountMismatch: { procedure_id, pdf_amount: 1 } });

    act(() => {
      result.current.handleStageCorrection("AmountMismatch-held", amount("held"));
      result.current.handleAcceptCorrection("AmountMismatch-chosen", amount("chosen"));
    });
    await act(async () => {
      await result.current.handleValidate();
    });

    expect(gateway.createFundPaymentWithAutoCorrections).toHaveBeenLastCalledWith(
      expect.objectContaining({ auto_corrections: [amount("chosen")] }),
    );
  });
});

// #61: two NotFoundIssue lines on the same date share one nearby_candidates
// list. handleAutoCorrectAll must give the second line its own CreateProcedure
// correction even when the first line already has a (line-scoped) link.
describe("useReconciliationModal — handleAutoCorrectAll with two shared-candidate NotFound lines (#61)", () => {
  const onClose = vi.fn();

  const sharedCandidates = [
    {
      procedure_id: "proc-a",
      patient_name: "DUPONT",
      ssn: "",
      procedure_date: "2026-02-28",
      fund_id: "fund-line",
      amount: 23000,
      gap: 0,
      differences: [],
    },
  ];

  const makeNotFound = (lineIndex: number, amount: number) => ({
    type: "NotFoundIssue",
    data: {
      pdf_line: {
        line_index: lineIndex,
        payment_date: "2026-03-10",
        invoice_number: `${lineIndex}`,
        fund_name: "CPAM",
        patient_name: "DUPONT",
        ssn: "123",
        nature: "SF",
        procedure_start_date: "2026-02-28",
        procedure_end_date: "2026-02-28",
        is_period: false,
        amount,
      },
      nearby_candidates: sharedCandidates,
      refund_sources: NO_SOURCES,
    },
  });

  const RECONCILE_TWO_NOT_FOUND = {
    candidates: [],
    already_imported_groups: [],
    left_out_groups: [],
    unread_groups: [],
    recap: { procedure_count: 0, total_amount: 0, payments: [] },
    issue_count: 2,
    blocking_issue_count: 0,
    pdf_date_range: { start: "2026-02-28", end: "2026-02-28" },
    reconciliation: { matches: [makeNotFound(0, 23000), makeNotFound(1, 3500)] },
  };

  beforeEach(() => {
    vi.clearAllMocks();
    mockExtract.mockResolvedValue({ success: true, data: "PDF text" });
    // biome-ignore lint/suspicious/noExplicitAny: test fixture
    mockParse.mockResolvedValue(PDF_WITH_LINE as any);
    // biome-ignore lint/suspicious/noExplicitAny: discriminated-union widening
    mockReconcile.mockResolvedValue({ success: true, data: RECONCILE_TWO_NOT_FOUND } as any);
  });

  it("gives the second line its own CreateProcedure even when the first is already linked", async () => {
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", onClose));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    // Pre-link the shared candidate to line 0 only (line-scoped key).
    act(() =>
      result.current.handleAcceptCorrection("LinkProcedure-0-proc-a", {
        LinkProcedure: {
          line_index: 0,
          procedure_id: "proc-a",
          pdf_ssn: "123",
          pdf_fund_label: "CPAM",
          pdf_amount: 23000,
          payment_date: "2026-03-10",
        },
      }),
    );

    act(() => result.current.handleAutoCorrectAll());

    // Line 1 still needs resolution → it gets its own CreateProcedure.
    expect(result.current.acceptedKeys.has("CreateProcedure-1")).toBe(true);
    // Line 0 was already linked → no CreateProcedure created for it.
    expect(result.current.acceptedKeys.has("CreateProcedure-0")).toBe(false);
  });
});

describe("useReconciliationModal — the automatic correction of negative lines (PDM-064)", () => {
  async function autoCorrect(matches: ReconciliationMatch[], link = false) {
    vi.clearAllMocks();
    mockExtract.mockResolvedValue({ success: true, data: "PDF text" });
    mockParse.mockResolvedValue(PDF_WITH_LINE);
    mockReconcile.mockResolvedValue({
      success: true,
      data: {
        ...RECONCILE_NO_ANOMALIES,
        already_imported: false,
        recap: { procedure_count: 0, total_amount: 0, payments: [] },
        issue_count: matches.length,
        reconciliation: { matches },
      },
    });
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", vi.fn()));
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    if (link) {
      act(() =>
        result.current.handleAcceptCorrection("LinkRefund-1", {
          LinkRefund: {
            line: takenBackIssue(1).data.pdf_line,
            source_procedure_id: "paid-1",
          },
        }),
      );
    }
    act(() => result.current.handleAutoCorrectAll());
    return result;
  }

  it("FPA-S6: leaves a line with a source to the user, and Validate stays disabled", async () => {
    const result = await autoCorrect([takenBackIssue(1)]);

    expect(result.current.acceptedKeys.size).toBe(0);
    expect(result.current.canValidate).toBe(false);
  });

  it("creates a line with no source, with no link", async () => {
    const result = await autoCorrect([takenBackIssue(1, NO_SOURCES)]);

    expect([...result.current.acceptedKeys]).toEqual(["CreateProcedure-1"]);
  });

  it("keeps a link, and creates the line its source was the only one of", async () => {
    const result = await autoCorrect([takenBackIssue(1), takenBackIssue(2)], true);

    expect([...result.current.acceptedKeys]).toEqual(["LinkRefund-1", "CreateProcedure-2"]);
  });
});

// F27: a typed gateway error must surface a (translated) message through the
// presenter, not crash or leave the modal stuck loading.
describe("useReconciliationModal — typed gateway error surfaces a message (F27)", () => {
  it("sets error and renders no reconciliation data when extract returns a typed error", async () => {
    vi.clearAllMocks();
    mockExtract.mockResolvedValue({ success: false, error: { code: "PdfPathRejected" } });

    const { result } = renderHook(() => useReconciliationModal("/bad.pdf", vi.fn()));

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    // F27: the hook stores the typed error, not a pre-translated string.
    expect(result.current.error).toEqual({ kind: "typed", error: { code: "PdfPathRejected" } });
    expect(result.current.reconciliationData).toBeNull();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("surfaces a validation error when getUnreconciledProceduresInRange returns a typed error", async () => {
    vi.clearAllMocks();
    mockExtract.mockResolvedValue({ success: true, data: "PDF text" });
    // biome-ignore lint/suspicious/noExplicitAny: test fixture
    mockParse.mockResolvedValue(PDF_WITH_LINE as any); // valid date range
    // No anomalies → canValidate=true; PDM-063 makes validation explicit.
    // biome-ignore lint/suspicious/noExplicitAny: discriminated-union widening
    mockReconcile.mockResolvedValue({ success: true, data: RECONCILE_NO_ANOMALIES } as any);
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: true,
      data: [],
    });
    vi.mocked(gateway.getUnreconciledProceduresInRange).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });

    const { result } = renderHook(() => useReconciliationModal("/test.pdf", vi.fn()));

    await waitFor(() => expect(result.current.canValidate).toBe(true));
    await act(async () => {
      await result.current.handleValidate();
    });

    await waitFor(() =>
      expect(result.current.validationError).toEqual({
        kind: "typed",
        error: { code: "DatabaseError" },
      }),
    );
    expect(result.current.unreconciledReport).toBeNull();
    // SND-013 — recorded all the same: the message says it, the refusal's sound is the only one.
    expect(toastService.showSilently).toHaveBeenCalledWith("success", expect.any(String));
    expect(toastService.show).not.toHaveBeenCalled();
    expect(vi.mocked(soundService.play).mock.calls).toEqual([["refused"]]);
  });
});

// #392 (FPA-211, PDM-064): a procedure with a dispute staged takes no amount correction from
// "Auto-correct all"; the line's other anomalies are still corrected.
describe("useReconciliationModal — handleAutoCorrectAll keeps a disputed amount (#392)", () => {
  const onClose = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    mockExtract.mockResolvedValue({ success: true, data: "PDF text" });
    // biome-ignore lint/suspicious/noExplicitAny: test fixture
    mockParse.mockResolvedValue(PDF_WITH_LINE as any);
    const match = RECONCILE_WITH_ANOMALY.reconciliation.matches[0];
    const data = {
      ...RECONCILE_WITH_ANOMALY,
      reconciliation: {
        matches: [
          {
            ...match,
            data: {
              ...match?.data,
              db_match: { ...match?.data.db_match, anomalies: ["AmountMismatch", "FundMismatch"] },
            },
          },
        ],
      },
    };
    // biome-ignore lint/suspicious/noExplicitAny: test fixture — ReconciliationMatch is a discriminated union that TypeScript widens
    mockReconcile.mockResolvedValue({ success: true, data } as any);
  });

  it("stages no AmountMismatch on a procedure whose amount is disputed", async () => {
    const { result } = renderHook(() => useReconciliationModal("/test.pdf", onClose));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() =>
      result.current.handleAcceptCorrection("DisputeAmount-proc-1", {
        DisputeAmount: { procedure_id: "proc-1", paid_amount: 40000 },
      }),
    );
    act(() => result.current.handleAutoCorrectAll());

    expect(result.current.acceptedKeys.has("AmountMismatch-proc-1")).toBe(false);
    expect(result.current.autoCorrections.has("AmountMismatch-proc-1")).toBe(false);
    expect(result.current.autoCorrections.get("FundMismatch-proc-1")).toEqual({
      FundMismatch: { procedure_id: "proc-1", pdf_fund_label: "CPAM" },
    });
  });
});

// PDM-082 (ticket #424): a dispute the backend refuses is said, and the staged corrections stay.
describe("useReconciliationModal — a refused dispute amount (PDM-082)", () => {
  it("ticket #424: surfaces DisputedAmountOutOfRange and keeps the staged corrections", async () => {
    vi.clearAllMocks();
    mockExtract.mockResolvedValue({ success: true, data: "PDF text" });
    // biome-ignore lint/suspicious/noExplicitAny: test fixture
    mockParse.mockResolvedValue(PDF_WITH_LINE as any);
    // biome-ignore lint/suspicious/noExplicitAny: discriminated-union widening
    mockReconcile.mockResolvedValue({ success: true, data: RECONCILE_WITH_ANOMALY } as any);
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: false,
      error: { code: "DisputedAmountOutOfRange", procedure_id: "proc-1" },
    });

    const { result } = renderHook(() => useReconciliationModal("/test.pdf", vi.fn()));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    const dispute: AutoCorrection = {
      DisputeAmount: { procedure_id: "proc-1", paid_amount: 60000 },
    };
    act(() => result.current.handleAcceptCorrection("DisputeAmount-proc-1", dispute));
    await act(async () => {
      await result.current.handleValidate();
    });

    expect(result.current.validationError).toEqual({
      kind: "typed",
      error: { code: "DisputedAmountOutOfRange", procedure_id: "proc-1" },
    });
    expect(result.current.acceptedKeys.has("DisputeAmount-proc-1")).toBe(true);
    expect(result.current.autoCorrections.get("DisputeAmount-proc-1")).toEqual(dispute);
  });
});
