import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en/fund-payment-match.json";
import { soundService } from "@/ui/sound/soundService";
import * as gateway from "../gateway";
import { NO_SOURCES } from "../shared/__fixtures__/refundSources";
import { ReconciliationModal } from "./ReconciliationModal";

// Mock the gateway — includes the two new PDF functions added in PR 3
vi.mock("../gateway", () => ({
  extractPdfText: vi.fn(),
  parsePdfText: vi.fn(),
  reconcileAndCreateCandidates: vi.fn(),
  createFundPaymentWithAutoCorrections: vi.fn(),
  getUnreconciledProceduresInRange: vi.fn(),
  checkDistribution: vi.fn(),
  exportAndOpenReportPdf: vi.fn(),
}));

// Mock logger
vi.mock("@/infra/logger", () => ({
  logger: {
    debug: vi.fn(),
    info: vi.fn(),
    warn: vi.fn(),
    error: vi.fn(),
  },
}));

// Mock the funds slice of the app store — `ReconciliationModal` reads it to
// build a `fundIdToLabel` Map for FundMismatch row formatting.
vi.mock("@/infra/cache/store", () => ({
  useCacheStore: (selector: (state: { funds: unknown[] }) => unknown) => selector({ funds: [] }),
}));

// Toast service — `useReportGeneration` calls `toastService.show("error", …)`
// on PDF generation failure (FPR-014). `useReconciliationModal` also fires a
// success toast on validation; we mock the singleton so all calls land in one place.
const mockToastShow = vi.hoisted(() => vi.fn());
vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: mockToastShow, showSilently: vi.fn(), subscribe: vi.fn(() => vi.fn()) },
}));

const mockParsedData = {
  groups: [
    {
      fund_label: "CPAM n° 931",
      fund_full_name: "Caisse d'assurance maladie",
      payment_date: "2025-05-02",
      total_amount: 38.4,
      is_read: true,
      is_total_valid: true,
      lines_total: 38.4,
      lines: [
        {
          line_index: 0,
          payment_date: "2025-05-02",
          invoice_number: "012345678",
          fund_name: "CPAM n° 931",
          patient_name: "DISCO ONE",
          ssn: "1234567890123",
          nature: "SF",
          procedure_start_date: "2025-04-28",
          procedure_end_date: "2025-04-28",
          is_period: false,
          amount: 38.4,
        },
      ],
    },
  ],
  unparsed_line_count: 0,
  unparsed_lines: [],
  unclosed_dates: null,
};

const mockPdfLineForModal = {
  line_index: 0,
  payment_date: "2025-05-02",
  invoice_number: "012345678",
  fund_name: "CPAM n° 931",
  patient_name: "DISCO ONE",
  ssn: "1234567890123",
  nature: "SF",
  procedure_start_date: "2025-04-28",
  procedure_end_date: "2025-04-28",
  is_period: false,
  amount: 38.4,
};

const mockDbMatchForModal = {
  procedure_id: "proc-1",
  procedure_date: "2025-04-28",
  fund_id: "fund-1",
  amount: 38.4,
  anomalies: [],
};

const mockDbMatchWithAnomalyForModal = {
  procedure_id: "proc-1",
  procedure_date: "2025-04-28",
  fund_id: "fund-1",
  amount: 50.0,
  anomalies: ["AmountMismatch"],
};

const mockReconciliationNoAnomalies = {
  candidates: [
    {
      fund_label: "CPAM n° 931",
      payment_date: "2025-05-02",
      total_amount: 38.4,
      matched_amount: 38.4,
      is_fully_covered: true,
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
  pdf_date_range: { start: "2025-04-28", end: "2025-04-28" },
  reconciliation: {
    matches: [
      {
        type: "PerfectSingleMatch",
        data: {
          pdf_line: mockPdfLineForModal,
          db_match: mockDbMatchForModal,
        },
      },
    ],
  },
};

const mockReconciliationWithAnomaly = {
  candidates: [
    {
      fund_label: "CPAM n° 931",
      payment_date: "2025-05-02",
      total_amount: 38.4,
      matched_amount: 50.0,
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
  pdf_date_range: { start: "2025-04-28", end: "2025-04-28" },
  reconciliation: {
    matches: [
      {
        type: "SingleMatchIssue",
        data: {
          pdf_line: {
            ...mockPdfLineForModal,
            amount: 50.0,
          },
          db_match: mockDbMatchWithAnomalyForModal,
        },
      },
    ],
  },
};

describe("ReconciliationModal", () => {
  const mockFilePath = "/tmp/test.pdf";
  const mockOnClose = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    (gateway.extractPdfText as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: "PDF text content",
    });
    (gateway.parsePdfText as ReturnType<typeof vi.fn>).mockResolvedValue(mockParsedData);
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: mockReconciliationNoAnomalies,
    });
    (gateway.getUnreconciledProceduresInRange as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: { procedures: [], total_amount: 0 },
    });
  });

  // PDM-060, PDM-063 — validation is never automatic: Validate is disabled while any
  // anomaly is unresolved and nothing is committed without the explicit click.
  it("does not validate (and keeps Validate disabled) while unresolved anomalies exist", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: mockReconciliationWithAnomaly,
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await waitFor(() => {
      expect(screen.getByText(/Auto-correct all/)).toBeInTheDocument();
    });

    expect(screen.getByRole("button", { name: "Validate" })).toBeDisabled();
    expect(gateway.createFundPaymentWithAutoCorrections).not.toHaveBeenCalled();
  });

  // PDM-063 — auto-correcting only STAGES corrections; the backend is not hit
  // until the user explicitly clicks Validate.
  it("stages corrections on auto-correct, then commits only on explicit Validate", async () => {
    const user = userEvent.setup();

    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: mockReconciliationWithAnomaly,
    });
    (gateway.createFundPaymentWithAutoCorrections as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: [],
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await waitFor(() => {
      expect(screen.getByText(/Auto-correct all/)).toBeInTheDocument();
    });

    await user.click(screen.getByText(/Auto-correct all/));

    // Staging is purely in-memory — no backend call yet.
    expect(gateway.createFundPaymentWithAutoCorrections).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Validate" }));

    await waitFor(() => {
      expect(gateway.createFundPaymentWithAutoCorrections).toHaveBeenCalled();
    });
  });

  // PDM-062 — un-handle: a resolved anomaly can be reverted, which re-disables
  // Validate and re-exposes the correction action.
  it("un-handles a resolved anomaly so it can be corrected again", async () => {
    const user = userEvent.setup();

    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: mockReconciliationWithAnomaly,
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await user.click(await screen.findByText(/Auto-correct all/));

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Validate" })).toBeEnabled();
    });

    await user.click(screen.getByText("Modify"));

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Validate" })).toBeDisabled();
    });
    expect(screen.getByText(/Auto-correct all/)).toBeInTheDocument();
    expect(gateway.createFundPaymentWithAutoCorrections).not.toHaveBeenCalled();
  });

  it("commits with no corrections when no anomalies, after clicking Validate", async () => {
    const user = userEvent.setup();

    (gateway.createFundPaymentWithAutoCorrections as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: [],
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    const validateButton = await screen.findByRole("button", { name: "Validate" });

    // Not auto-fired even though there is nothing to resolve.
    expect(gateway.createFundPaymentWithAutoCorrections).not.toHaveBeenCalled();

    await user.click(validateButton);

    await waitFor(() => {
      expect(gateway.createFundPaymentWithAutoCorrections).toHaveBeenCalledWith({
        candidates: mockReconciliationNoAnomalies.candidates,
        auto_corrections: [],
      });
    });
  });

  it("shows the already-imported empty state and never dispatches downstream commands when the backend flags the PDF as already imported", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        ...mockReconciliationNoAnomalies,
        already_imported: true,
        left_out_groups: [
          { fund_label: "CPAM n° 951", payment_date: "2025-05-02", total_amount: -23000 },
        ],
      },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await waitFor(() => {
      expect(screen.getByText(/PDF already imported/i)).toBeInTheDocument();
    });
    // PDM-084, FPA-058: the whole message, and no group named beside it.
    expect(screen.getByText(en.modal.already_imported.body)).toBeInTheDocument();
    expect(screen.queryByText(/CPAM n° 951/)).not.toBeInTheDocument();

    // Downstream commands must NOT fire — the bug-#1 regression depends on
    // never calling create_fund_payment_with_auto_corrections on a duplicate.
    expect(gateway.createFundPaymentWithAutoCorrections).not.toHaveBeenCalled();
    expect(gateway.getUnreconciledProceduresInRange).not.toHaveBeenCalled();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("calls getUnreconciledProceduresInRange with date range derived from PDF after validation", async () => {
    const user = userEvent.setup();

    (gateway.createFundPaymentWithAutoCorrections as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: [],
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await user.click(await screen.findByRole("button", { name: "Validate" }));

    await waitFor(() => {
      expect(gateway.getUnreconciledProceduresInRange).toHaveBeenCalledWith(
        "2025-04-28",
        "2025-04-28",
      );
    });

    expect(mockOnClose).not.toHaveBeenCalled();
  });

  it("FPA-500: lists the unreconciled procedures and the dates they were looked for in", async () => {
    const user = userEvent.setup();
    (gateway.createFundPaymentWithAutoCorrections as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: [],
    });
    (gateway.getUnreconciledProceduresInRange as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        total_amount: 0,
        procedures: [
          {
            procedure_id: "proc-9",
            patient_name: "DISCO TWO",
            ssn: "2234567890123",
            procedure_date: "2025-04-27",
            fund_id: "fund-line",
            amount: 23000,
            gap: 0,
            differences: [],
          },
        ],
      },
    });
    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await user.click(await screen.findByRole("button", { name: "Validate" }));

    const row = (await screen.findByText("DISCO TWO")).closest("tr");
    expect(row).toHaveTextContent("27/04/2025DISCO TWO2234567890123€23.00");
    expect(screen.getByText(/28\/04\/2025.*28\/04\/2025/)).toBeInTheDocument();
  });

  it("closes modal when clicking Close in unreconciled report", async () => {
    const user = userEvent.setup();

    (gateway.createFundPaymentWithAutoCorrections as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: [],
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await user.click(await screen.findByRole("button", { name: "Validate" }));

    await waitFor(() => {
      expect(screen.getByText(/Unreconciled procedures/)).toBeInTheDocument();
    });

    await user.click(screen.getByText("Close"));

    expect(mockOnClose).toHaveBeenCalled();
  });

  it("shows error state when PDF reconciliation fails to load", async () => {
    // F27: the gateway no longer throws — it returns a typed error that the
    // hook maps through the presenter to a translated message.
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await waitFor(() => {
      expect(screen.getByText(/database/i)).toBeInTheDocument();
    });
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  // FPR-011 — Report button visible in report step, calls gateway.exportAndOpenReportPdf on click
  it("shows Report button in report step and calls gateway.exportAndOpenReportPdf on click", async () => {
    const user = userEvent.setup();

    (gateway.createFundPaymentWithAutoCorrections as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: [],
    });
    (gateway.exportAndOpenReportPdf as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: "/home/phil/Downloads/rapport.pdf",
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await user.click(await screen.findByRole("button", { name: "Validate" }));

    await waitFor(() => {
      expect(screen.getByText(/Unreconciled procedures/)).toBeInTheDocument();
    });

    const reportButton = screen.getByRole("button", { name: /report/i });
    expect(reportButton).toBeInTheDocument();

    await user.click(reportButton);

    await waitFor(() => {
      expect(gateway.exportAndOpenReportPdf).toHaveBeenCalled();
    });
  });

  // FPR-014 — exportAndOpenReportPdf returns a typed error → error toast shown, modal stays open
  it("shows error toast when exportAndOpenReportPdf returns an error", async () => {
    const user = userEvent.setup();

    (gateway.createFundPaymentWithAutoCorrections as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: [],
    });
    (gateway.exportAndOpenReportPdf as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: false,
      error: { code: "WriteFailed" },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await user.click(await screen.findByRole("button", { name: "Validate" }));

    await waitFor(() => {
      expect(screen.getByText(/Unreconciled procedures/)).toBeInTheDocument();
    });

    const reportButton = screen.getByRole("button", { name: /report/i });
    await user.click(reportButton);

    // FPR-014: error toast surfaces the failure
    await waitFor(() => {
      expect(mockToastShow).toHaveBeenCalledWith("error", expect.any(String));
    });

    // Modal remains open — onClose not called
    expect(mockOnClose).not.toHaveBeenCalled();
  });

  it("does not show Report button during reconciliation workflow (non-report steps)", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: mockReconciliationWithAnomaly,
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await waitFor(() => {
      expect(screen.getByText(/Auto-correct all/)).toBeInTheDocument();
    });

    expect(screen.queryByRole("button", { name: /report/i })).not.toBeInTheDocument();
  });

  it("shows error message when validation fails", async () => {
    const user = userEvent.setup();

    // F27: typed error from the gateway → presenter → translated message.
    (gateway.createFundPaymentWithAutoCorrections as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await user.click(await screen.findByRole("button", { name: "Validate" }));

    await waitFor(() => {
      expect(screen.getByText(/database/i)).toBeInTheDocument();
    });

    expect(mockOnClose).not.toHaveBeenCalled();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });
  // FPA-078 — a group the fund takes back is named, and the rest stays reviewable.
  it("names the groups left out of the import", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        ...mockReconciliationNoAnomalies,
        left_out_groups: [
          { fund_label: "CPAM n° 951", payment_date: "2026-08-26", total_amount: -26500 },
        ],
      },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    const notice = await screen.findByRole("status");
    expect(notice).toHaveAttribute("id", "reconciliation-modal-left-out-groups");
    expect(notice).toHaveTextContent("1 announced payment of this statement will not be imported");
    expect(notice).toHaveTextContent("CPAM n° 951");
    expect(screen.getByRole("button", { name: "Validate" })).toBeEnabled();
  });

  // FPA-S9 — a statement imported in part.
  it("names the payments already imported above the lines left to handle", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        ...mockReconciliationWithAnomaly,
        already_imported_groups: [
          { fund_label: "CPAM n° 931", payment_date: "2026-11-06", total_amount: 136800 },
          { fund_label: "CPAM n° 751", payment_date: "2026-11-09", total_amount: 60000 },
        ],
      },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent("2 announced payments of this statement are already imported");
    const rows = within(notice).getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent(/CPAM n° 931.*136[.,]80/);
    expect(rows[1]).toHaveTextContent(/CPAM n° 751.*60[.,]00/);
    expect(screen.getByRole("button", { name: "Validate" })).toBeDisabled();
  });

  const UNREAD = {
    fund_label: "Mutuelle générale",
    payment_date: "2026-05-02",
    total_amount: 60000,
  };

  it("FPA-S12: names the payment not read above the lines left to handle", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: { ...mockReconciliationWithAnomaly, unread_groups: [UNREAD] },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent("1 announced payment of this statement could not be read");
    expect(notice).toHaveTextContent(/Mutuelle générale.*60[.,]00/);
    expect(notice).toHaveTextContent("Enter it by hand");
    // The line of the payment read is still there to handle.
    expect(screen.getByRole("button", { name: "Validate" })).toBeDisabled();
    expect(screen.getByText(/Anomaly 1 of 1/)).toBeInTheDocument();
  });

  it("FPA-S14: beside payments all imported, still names the one not read", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        ...mockReconciliationWithAnomaly,
        candidates: [],
        recap: { procedure_count: 0, total_amount: 0, payments: [] },
        issue_count: 0,
        reconciliation: { matches: [] },
        already_imported_groups: [
          { fund_label: "CPAM n° 931", payment_date: "2026-05-02", total_amount: 412300 },
        ],
        unread_groups: [UNREAD],
      },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    const notices = await screen.findAllByRole("status");
    const notice = (text: string) => notices.find((n) => n.textContent?.includes(text));
    expect(notice("could not be read")).toHaveTextContent("Mutuelle générale");
    const imported = notice("CPAM n° 931");
    expect(imported).toHaveTextContent("It will not be imported a second time.");
    expect(imported).not.toHaveTextContent("below");
    expect(screen.getByRole("button", { name: "Validate" })).toBeDisabled();
  });

  it("FPA-S29: beside payments all imported, still shows the line not read", async () => {
    vi.mocked(gateway.parsePdfText).mockResolvedValue({
      groups: [],
      unparsed_line_count: 1,
      unparsed_lines: ["the line of Emma"],
      unclosed_dates: { start: "2026-04-27", end: "2026-04-27" },
    });
    vi.mocked(gateway.reconcileAndCreateCandidates).mockResolvedValue({
      success: true,
      data: {
        ...mockReconciliationWithAnomaly,
        candidates: [],
        recap: { procedure_count: 0, total_amount: 0, payments: [] },
        issue_count: 0,
        reconciliation: { matches: [] },
        already_imported: false,
        already_imported_groups: [
          { fund_label: "CPAM n° 931", payment_date: "2026-05-02", total_amount: 412300 },
        ],
      },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    expect(await screen.findByText("the line of Emma")).toBeInTheDocument();
    expect(screen.getByText(/It will not be imported a second time/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Validate" })).toBeDisabled();
  });

  it("offers nothing to validate when every group was left out", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        candidates: [],
        recap: { procedure_count: 0, total_amount: 0, payments: [] },
        issue_count: 0,
        blocking_issue_count: 0,
        pdf_date_range: null,
        reconciliation: { matches: [] },
        already_imported: false,
        already_imported_groups: [],
        unread_groups: [],
        left_out_groups: [
          { fund_label: "CPAM n° 951", payment_date: "2026-08-26", total_amount: -26500 },
        ],
      },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await screen.findByRole("status");
    expect(screen.queryByText(/no anomalies detected/i)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Validate" })).toBeDisabled();
  });

  it("PDM-061: a line with too many procedures alone keeps Validate disabled", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        ...mockReconciliationNoAnomalies,
        recap: { procedure_count: 0, total_amount: 0, payments: [] },
        issue_count: 1,
        blocking_issue_count: 1,
        reconciliation: {
          matches: [
            {
              type: "TooManyMatchIssue",
              data: { pdf_line: mockPdfLineForModal, candidate_ids: ["a", "b"] },
            },
          ],
        },
      },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    expect(await screen.findByRole("button", { name: "Validate" })).toBeDisabled();
  });

  it("#1097: Escape on the link's confirmation closes it alone, the window and its corrections stay", async () => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        ...mockReconciliationWithAnomaly,
        recap: { procedure_count: 0, total_amount: 0, payments: [] },
        issue_count: 2,
        reconciliation: {
          matches: [
            ...mockReconciliationWithAnomaly.reconciliation.matches,
            {
              type: "NotFoundIssue",
              data: {
                pdf_line: { ...mockPdfLineForModal, line_index: 1 },
                nearby_candidates: [
                  {
                    procedure_id: "proc-2",
                    patient_name: "Julie Modèle",
                    ssn: "2222222222222",
                    procedure_date: "2025-04-28",
                    fund_id: "fund-line",
                    expected_payment_method: "FUND",
                    amount: 38.4,
                    gap: 0,
                    differences: [],
                    is_other_patients: true,
                  },
                ],
                ssn_holder: { name: "Claire Exemple" },
                refund_sources: NO_SOURCES,
              },
            },
          ],
        },
      },
    });
    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);
    fireEvent.click(await screen.findByRole("button", { name: /Apply PDF amount/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Link this procedure" }));

    fireEvent(
      screen.getByRole("dialog", { name: "Link another patient's procedure?" }),
      new Event("cancel", { bubbles: false, cancelable: true }),
    );

    expect(
      screen.queryByRole("dialog", { name: "Link another patient's procedure?" }),
    ).not.toBeInTheDocument();
    expect(mockOnClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Previous anomaly" }));
    expect(screen.getByText("Modify")).toBeInTheDocument();
  });

  // PDM-065 (ticket #464): auto-correct-all is hidden while manual work remains.
  it.each([
    [
      "a TooManyMatchIssue",
      1,
      {
        type: "TooManyMatchIssue",
        data: { pdf_line: mockPdfLineForModal, candidate_ids: ["a", "b"] },
      },
    ],
    [
      "an unresolved GroupMatchIssue",
      0,
      {
        type: "GroupMatchIssue",
        data: {
          pdf_line: mockPdfLineForModal,
          db_matches: [
            { ...mockDbMatchWithAnomalyForModal, procedure_id: "proc-a" },
            { ...mockDbMatchWithAnomalyForModal, procedure_id: "proc-b" },
          ],
        },
      },
    ],
  ])("hides Auto-correct all with %s", async (_, blockingIssueCount, match) => {
    (gateway.reconcileAndCreateCandidates as ReturnType<typeof vi.fn>).mockResolvedValue({
      success: true,
      data: {
        ...mockReconciliationWithAnomaly,
        recap: { procedure_count: 0, total_amount: 0, payments: [] },
        issue_count: 2,
        blocking_issue_count: blockingIssueCount,
        reconciliation: {
          matches: [...mockReconciliationWithAnomaly.reconciliation.matches, match],
        },
      },
    });

    render(<ReconciliationModal filePath={mockFilePath} onClose={mockOnClose} />);

    await screen.findByRole("button", { name: "Validate" });
    await waitFor(() => expect(screen.queryByText(/Auto-correct all/)).not.toBeInTheDocument());
  });
});
