/**
 * The cards of a statement played in the whole window, the gateway alone replaced:
 * what one card does to the others and to the validation.
 */
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  DbMatch,
  LeftOutPdfGroup,
  NormalizedPdfLine,
  NotFoundCandidate,
  ReconciliationMatch,
} from "@/bindings";
import { soundService } from "@/ui/sound/soundService";
import * as gateway from "../gateway";
import { NO_SOURCES } from "../shared/__fixtures__/refundSources";
import { ReadingWarningsNotice } from "./ReadingWarningsNotice";
import { ReconciliationModal } from "./ReconciliationModal";

vi.mock("../gateway", () => ({
  extractPdfText: vi.fn(),
  parsePdfText: vi.fn(),
  reconcileAndCreateCandidates: vi.fn(),
  createFundPaymentWithAutoCorrections: vi.fn(),
  getUnreconciledProceduresInRange: vi.fn(),
  checkDistribution: vi.fn(),
  checkSplitIntoProcedures: vi.fn(),
}));

const pdfLine = (index: number, over: Partial<NormalizedPdfLine> = {}): NormalizedPdfLine => ({
  line_index: index,
  payment_date: "2026-10-05",
  invoice_number: `F-${index}`,
  fund_name: "CPAM n° 931",
  patient_name: "EXEMPLE CLAIRE",
  ssn: "2850000000001",
  nature: "SF",
  procedure_start_date: "2026-09-14",
  procedure_end_date: "2026-09-14",
  is_period: false,
  amount: 60000,
  ...over,
});

const claires: NotFoundCandidate = {
  procedure_id: "p-claire",
  patient_name: "Claire Exemple",
  ssn: "",
  procedure_date: "2026-09-14",
  fund_id: "fund-line",
  expected_payment_method: "FUND",
  amount: 60000,
  gap: 0,
  differences: [],
  is_other_patients: false,
};

const notFound = (line: NormalizedPdfLine, nearby: NotFoundCandidate[] = [], isHeld = false) =>
  ({
    type: "NotFoundIssue",
    data: {
      pdf_line: line,
      nearby_candidates: nearby,
      ssn_holder: isHeld ? { name: "Julie Modèle" } : null,
      refund_sources: NO_SOURCES,
    },
  }) as ReconciliationMatch;

const billed40 = (id: string, day: string): DbMatch => ({
  procedure_id: id,
  procedure_date: day,
  fund_id: "fund-other",
  amount: 40000,
  anomalies: ["FundMismatch"],
});
const distribution = {
  type: "GroupMatchIssue",
  data: {
    pdf_line: pdfLine(0, {
      procedure_start_date: "2026-09-01",
      procedure_end_date: "2026-09-30",
      is_period: true,
      amount: 80000,
    }),
    db_matches: [billed40("first", "2026-09-07"), billed40("second", "2026-09-14")],
  },
} as ReconciliationMatch;

const onClose = vi.fn();

async function open(
  matches: ReconciliationMatch[],
  issueCount = matches.length,
  leftOut: LeftOutPdfGroup[] = [],
) {
  vi.mocked(gateway.reconcileAndCreateCandidates).mockResolvedValue({
    success: true,
    data: {
      candidates: [
        {
          fund_label: "CPAM n° 931",
          payment_date: "2026-10-05",
          total_amount: 80000,
          matched_amount: 80000,
          is_fully_covered: true,
          lines: [],
          recorded_for_others: [],
        },
      ],
      already_imported: false,
      already_imported_groups: [],
      left_out_groups: leftOut,
      unread_groups: [],
      recap: { procedure_count: 0, total_amount: 0, payments: [] },
      issue_count: issueCount,
      blocking_issue_count: 0,
      pdf_date_range: { start: "2026-09-01", end: "2026-09-30" },
      reconciliation: { matches },
    },
  } as never);
  const user = userEvent.setup();
  render(<ReconciliationModal filePath="/tmp/statement.pdf" onClose={onClose} />);
  await screen.findByRole("button", { name: "Validate" });
  return user;
}

const validate = () => screen.getByRole("button", { name: "Validate" });
const amountField = (id: string) => document.getElementById(`amount-${id}`) as HTMLInputElement;
const type = async (user: ReturnType<typeof userEvent.setup>, id: string, value: string) => {
  await user.clear(amountField(id));
  await user.type(amountField(id), value);
};

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(gateway.extractPdfText).mockResolvedValue({ success: true, data: "text" });
  vi.mocked(gateway.parsePdfText).mockResolvedValue({
    groups: [],
    unparsed_line_count: 0,
    unparsed_lines: [],
    unclosed_dates: null,
  });
});

describe("a nearby procedure linked to a line (PDM-068)", () => {
  const offered = () => screen.queryByRole("button", { name: "Link this procedure" });

  it("FPA-S22: is not offered on the other line, until that link is dropped", async () => {
    const user = await open([notFound(pdfLine(0), [claires]), notFound(pdfLine(1), [claires])]);
    await user.click(offered() as HTMLElement);

    await user.click(screen.getByRole("button", { name: "Next anomaly" }));

    await screen.findByText("Anomaly 2 of 2");
    expect(offered()).toBeNull();

    await user.click(screen.getByRole("button", { name: "Previous anomaly" }));
    await user.click(screen.getByRole("button", { name: /Modify/ }));
    expect(offered()).not.toBeNull();
    await user.click(screen.getByRole("button", { name: "Next anomaly" }));
    expect(offered()).not.toBeNull();
  });

  it("PDM-083: the window says that a procedure is linked twice, and nothing was saved", async () => {
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: false,
      error: { code: "ProcedureLinkedTwice", procedure_id: "p-claire" },
    });
    const user = await open([], 0);

    await user.click(validate());

    const said = await waitFor(() => {
      const notice = document.getElementById("reconciliation-modal-validation-error");
      expect(notice).not.toBeNull();
      return notice;
    });
    expect(said).toHaveTextContent(
      "A procedure is linked to several lines of the statement: nothing was saved. Change one of these links, then validate again.",
    );
  });
});

describe("a nearby procedure that differs from its line (FPA-240A)", () => {
  /** Billed 80, with no fund, for a line of 60. */
  const differs: NotFoundCandidate = {
    ...claires,
    fund_id: null,
    amount: 80000,
    gap: 20000,
    differences: ["AmountMismatch", "FundMismatch"],
  };
  const button = (name: string | RegExp) => screen.getByRole("button", { name });
  const linkIt = async (...lines: ReconciliationMatch[]) => {
    const user = await open([notFound(pdfLine(0), [differs]), ...lines]);
    await user.click(button("Link this procedure"));
    return user;
  };
  const sent = () =>
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mock.calls[0]?.[0].auto_corrections;
  const link = { LinkProcedure: expect.objectContaining({ pdf_amount: 60000 }) };
  const itsFund = { FundMismatch: { procedure_id: "p-claire", pdf_fund_label: "CPAM n° 931" } };

  beforeEach(() => {
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: false,
      error: { code: "LinkedProcedureDiffers", procedure_id: "p-claire" },
    });
  });

  it("FPA-161: says its fund and how it differs before it is linked", async () => {
    await open([notFound(pdfLine(0), [differs])]);

    expect(screen.getByText(/No fund/)).toHaveTextContent("20.00 more than the line");
    expect(screen.getByText(/No fund/)).toHaveTextContent("Fund mismatch");
  });

  it("FPA-S32, FPA-S33: is linked once its amount is disputed and its fund corrected", async () => {
    const user = await linkIt();
    expect(screen.queryByText("Will be linked")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Create|Split/ })).not.toBeInTheDocument();
    expect(validate()).toBeDisabled();

    await user.click(button(/^Dispute/));
    expect(validate()).toBeDisabled();
    await user.click(button("Apply PDF fund"));

    expect(screen.getByText("Will be linked")).toBeInTheDocument();
    expect(screen.getByText(/80\.00 · Disputed/)).toBeInTheDocument();
    await user.click(validate());
    const dispute = { DisputeAmount: { procedure_id: "p-claire", paid_amount: 60000 } };
    expect(sent()).toEqual([link, dispute, itsFund]);
  });

  it("FPA-S34, PDM-057: Enter corrects the amount, then the fund", async () => {
    const user = await linkIt();
    (document.activeElement as HTMLElement).blur();

    await user.keyboard("{Enter}{Enter}");

    await user.click(validate());
    const amount = { AmountMismatch: { procedure_id: "p-claire", pdf_amount: 60000 } };
    expect(sent()).toEqual([link, amount, itsFund]);
  });

  it("PDM-064: the automatic correction corrects a link being settled, but not a dispute", async () => {
    const user = await linkIt();
    await user.click(button(/^Dispute/));

    await user.click(button("Auto-correct all"));

    await user.click(validate());
    expect(sent()).toEqual([link, { DisputeAmount: expect.anything() }, itsFund]);
  });

  it("PDM-023: `Do not link` gives the card's actions back and drops what was chosen", async () => {
    const user = await linkIt();
    await user.click(button(/^Dispute/));

    await user.click(button("Do not link this procedure"));
    await user.click(button("Link this procedure"));

    expect(button(/^Dispute/)).toBeInTheDocument();
  });

  it("PDM-023: another card shown drops the link and what was chosen", async () => {
    const user = await linkIt(notFound(pdfLine(1), [differs]));
    await user.click(button(/^Dispute/));

    await user.click(button("Next anomaly"));
    expect(button("Link this procedure")).toBeInTheDocument();
    await user.click(button("Previous anomaly"));
    await user.click(button("Link this procedure"));

    expect(button(/^Dispute/)).toBeInTheDocument();
  });

  it("PDM-062: Modify on another line keeps what was chosen for the procedure", async () => {
    const user = await linkIt(notFound(pdfLine(1), [differs]));
    await user.click(button(/^Dispute/));
    await user.click(button("Apply PDF fund"));
    await screen.findByText("Anomaly 2 of 2");
    await user.click(button("Create new procedure"));

    await user.click(button(/Modify/));

    await user.click(button("Previous anomaly"));
    expect(screen.getByText("Will be linked")).toBeInTheDocument();
  });

  it("PDM-022: another patient's procedure is settled once its link is confirmed", async () => {
    const user = await open([
      notFound(pdfLine(0), [{ ...differs, is_other_patients: true }], true),
    ]);
    await user.click(button("Link this procedure"));
    expect(screen.queryByRole("button", { name: /^Dispute/ })).not.toBeInTheDocument();

    const dialog = screen.getByRole("dialog", { name: "Link another patient's procedure?" });
    await user.click(within(dialog).getByRole("button", { name: "Link this procedure" }));

    expect(button(/^Dispute/)).toBeInTheDocument();
  });

  it("PDM-062: Modify on a settled link drops it and its corrections", async () => {
    const user = await linkIt();
    await user.click(button("Auto-correct all"));

    await user.click(button(/Modify/));
    await user.click(button("Link this procedure"));

    expect(button(/^Dispute/)).toBeInTheDocument();
    expect(button("Apply PDF fund")).toBeInTheDocument();
  });

  it("PDM-104: a refused validation says that a linked procedure was changed", async () => {
    const user = await linkIt();
    await user.click(button("Auto-correct all"));

    await user.click(validate());

    expect(await screen.findByText(/A procedure linked to a line/)).toHaveTextContent(
      "was changed in the meantime: nothing was saved. Close this window and reconcile the statement again.",
    );
  });
});

describe("a distribution (PDM-033 to PDM-038)", () => {
  // Billed 40 each: the backend accepts it once each amount below has its choice (FPA-304).
  beforeEach(() => {
    vi.mocked(gateway.checkDistribution).mockImplementation(async (_, shares) => ({
      success: true,
      data: shares.every(({ amount, choice }) => amount >= 40000 || choice !== null),
    }));
  });
  const validateDistribution = async (user: Awaited<ReturnType<typeof open>>) => {
    const button = () => screen.getByRole("button", { name: "Validate this distribution" });
    await waitFor(() => expect(button()).toBeEnabled());
    await user.click(button());
  };

  it("FPA-S25: a procedure paid less with no choice made keeps the line to handle", async () => {
    const user = await open([distribution]);
    await validateDistribution(user);
    await waitFor(() => expect(validate()).toBeEnabled());

    await type(user, "first", "30");
    await type(user, "second", "50");

    expect(validate()).toBeDisabled();
    expect(screen.queryByText("Resolved")).not.toBeInTheDocument();
    expect(gateway.createFundPaymentWithAutoCorrections).not.toHaveBeenCalled();

    await user.click(
      document.getElementById("fund-payment-match-group-dispute-first") as HTMLElement,
    );
    await waitFor(() => expect(validate()).toBeEnabled());
  });

  it("PDM-105: a line the backend finds unsettled is said above the buttons", async () => {
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: false,
      error: { code: "LineAmountsDiffer", line_index: 0 },
    });
    const user = await open([distribution]);
    await validateDistribution(user);
    await waitFor(() => expect(validate()).toBeEnabled());

    await user.click(validate());

    expect(await screen.findByText(/does not match its line/)).toHaveTextContent(
      "nothing was saved. Close this window and reconcile the statement again.",
    );
  });

  it("PDM-033: Modify gives the billed amounts back", async () => {
    const user = await open([distribution]);
    await type(user, "first", "45");
    await type(user, "second", "35");
    await user.click(
      document.getElementById("fund-payment-match-group-correct-second") as HTMLElement,
    );
    await validateDistribution(user);

    await user.click(await screen.findByRole("button", { name: /Modify/ }));

    expect([amountField("first").value, amountField("second").value]).toEqual(["40,00", "40,00"]);
    expect(validate()).toBeDisabled();
  });
});

describe("a card with nothing to correct (PDM-039)", () => {
  const alone = {
    type: "SingleMatchIssue",
    data: {
      pdf_line: pdfLine(0),
      db_match: { ...billed40("p-1", "2026-09-14"), amount: 60000, anomalies: [] },
    },
  } as ReconciliationMatch;

  it("is resolved from the start, and stays so after Modify (PDM-062)", async () => {
    const user = await open([alone]);
    expect(screen.getByText("Resolved")).toBeInTheDocument();
    await waitFor(() => expect(validate()).toBeEnabled());

    await user.click(screen.getByRole("button", { name: /Modify/ }));

    expect(screen.getByText("Resolved")).toBeInTheDocument();
    await waitFor(() => expect(validate()).toBeEnabled());
  });
});

describe("the automatic correction (PDM-064)", () => {
  it("corrects a date, and leaves a split already accepted as it is", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({ success: true, data: null });
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: true,
      data: [],
    });
    const late = {
      type: "SingleMatchIssue",
      data: {
        pdf_line: pdfLine(1),
        db_match: {
          ...billed40("p-1", "2026-09-13"),
          amount: 60000,
          anomalies: ["DateMismatch"],
        },
      },
    } as ReconciliationMatch;
    const user = await open([notFound(pdfLine(0)), late]);
    await user.click(screen.getByRole("button", { name: "Split into several procedures" }));
    await user.click(screen.getByRole("button", { name: "Validate the split" }));
    await screen.findByText("1 procedure will be created");

    await user.click(screen.getByRole("button", { name: "Auto-correct all" }));
    await user.click(validate());

    const sent = vi.mocked(gateway.createFundPaymentWithAutoCorrections).mock.calls[0]?.[0];
    expect(sent?.auto_corrections).toEqual([
      { SplitIntoProcedures: expect.anything() },
      { DateMismatch: { procedure_id: "p-1", pdf_date: "2026-09-14" } },
    ]);
  });
});

describe("Enter with a button focused (PDM-056)", () => {
  it("does what the button does, not what the card does", async () => {
    const user = await open([notFound(pdfLine(0)), notFound(pdfLine(1))]);
    screen.getByRole("button", { name: "Next anomaly" }).focus();

    await user.keyboard("{Enter}");

    expect(screen.getByText("Anomaly 2 of 2")).toBeInTheDocument();
    expect(screen.getByText("0 / 2 resolved")).toBeInTheDocument();
  });
});

describe("leaving the window (PDM-066)", () => {
  it.each(["Cancel", "Close modal"])("%s closes it with no question", async (name) => {
    const user = await open([notFound(pdfLine(0))]);
    await user.click(screen.getByRole("button", { name: "Create new procedure" }));

    await user.click(screen.getByRole("button", { name }));

    expect(onClose).toHaveBeenCalledOnce();
    expect(gateway.createFundPaymentWithAutoCorrections).not.toHaveBeenCalled();
  });
});

describe("the split editor in its card", () => {
  const month = pdfLine(0, {
    procedure_start_date: "2026-09-01",
    procedure_end_date: "2026-09-30",
    is_period: true,
  });
  const openEditor = async () => {
    const user = await open([notFound(month), notFound(pdfLine(1))]);
    await user.click(screen.getByRole("button", { name: "Split into several procedures" }));
    return user;
  };
  const rowDates = () => screen.queryAllByLabelText(/^Date of procedure/);

  it("PDM-079: recalls the line's dates and amount", async () => {
    await openEditor();

    expect(
      screen.getByText("One procedure per session, between 01/09/2026 and 30/09/2026."),
    ).toBeInTheDocument();
    expect(screen.getByText(/^expected .*60\.00/)).toBeInTheDocument();
  });

  it("PDM-073, PDM-074: a row added goes below, with no amount", async () => {
    const user = await openEditor();
    await user.type(screen.getByLabelText("Amount of procedure 1"), "20");

    await user.click(screen.getByRole("button", { name: "Add a procedure" }));

    expect(rowDates()).toHaveLength(2);
    expect(screen.getByLabelText("Amount of procedure 1")).toHaveValue("20,00");
    expect(screen.getByLabelText("Amount of procedure 2")).toHaveValue("");
  });

  it("PDM-078, PDM-100: the last row can go, and a split of no part is refused", async () => {
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
      success: false,
      error: { code: "SplitInvalid", reasons: ["NoPart", "TotalMismatch"], parts: [] },
    });
    const user = await openEditor();

    await user.click(screen.getByRole("button", { name: "Remove procedure 1" }));
    expect(rowDates()).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Validate the split" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Add at least one procedure.");
  });

  it("PDM-072: showing another card closes it, its rows lost", async () => {
    const user = await openEditor();
    await user.type(screen.getByLabelText("Amount of procedure 1"), "20");

    await user.click(screen.getByRole("button", { name: "Next anomaly" }));
    await user.click(screen.getByRole("button", { name: "Previous anomaly" }));

    expect(rowDates()).toHaveLength(0);
    expect(
      screen.getByRole("button", { name: "Split into several procedures" }),
    ).toBeInTheDocument();
  });
});

describe("a refused validation (PDM-069)", () => {
  it("keeps the cards, which can change and be validated again", async () => {
    vi.mocked(gateway.createFundPaymentWithAutoCorrections)
      .mockResolvedValueOnce({
        success: false,
        error: { code: "ProcedureLinkedTwice", procedure_id: "p-claire" },
      })
      .mockResolvedValueOnce({ success: true, data: [] });
    const user = await open([notFound(pdfLine(0), [claires])]);
    await user.click(screen.getByRole("button", { name: "Link this procedure" }));
    expect(screen.queryByRole("button", { name: "Auto-correct all" })).not.toBeInTheDocument(); // PDM-065
    await user.click(validate());
    await screen.findByText(/^A procedure is linked to several lines/);

    await user.click(screen.getByRole("button", { name: /Modify/ }));
    await user.click(screen.getByRole("button", { name: "Create new procedure" }));
    await user.click(validate());

    const sent = vi.mocked(gateway.createFundPaymentWithAutoCorrections).mock.calls;
    expect(sent.map(([request]) => request.auto_corrections.flatMap(Object.keys))).toEqual([
      ["LinkProcedure"],
      ["CreateProcedure"],
    ]);
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });
});

describe("what of the statement could not be read (PDM-088)", () => {
  it("is said above the cards until the validation, beside a payment left out (PDM-087)", async () => {
    vi.mocked(gateway.parsePdfText).mockResolvedValue({
      groups: [
        {
          fund_label: "CPAM n° 931",
          fund_full_name: "CPAM n° 931",
          payment_date: "2026-10-05",
          total_amount: 80000,
          is_read: true,
          is_total_valid: false,
          lines_total: 60000,
          lines: [],
        },
      ],
      unparsed_line_count: 2,
      unparsed_lines: ["a line", "another line"],
      unclosed_dates: null,
    });
    vi.mocked(gateway.createFundPaymentWithAutoCorrections).mockResolvedValue({
      success: true,
      data: [],
    });
    vi.mocked(gateway.getUnreconciledProceduresInRange).mockResolvedValue({
      success: true,
      data: { procedures: [], total_amount: 0 },
    });
    const user = await open([notFound(pdfLine(0))], 1, [
      { fund_label: "CPAM n° 951", payment_date: "2026-10-05", total_amount: -23000 },
    ]);

    const notice = document.getElementById("reconciliation-modal-reading-warnings") as HTMLElement;
    expect(notice).toHaveTextContent("1 announced payment whose total does not match its lines");
    expect(notice).toHaveTextContent(/stated total .*80\.00 · sum of lines .*60\.00/);
    expect(within(notice).getAllByRole("listitem")).toHaveLength(3);
    expect(document.getElementById("reconciliation-modal-left-out-groups")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Create new procedure" }));
    await user.click(validate());

    await waitFor(() => expect(gateway.getUnreconciledProceduresInRange).toHaveBeenCalled());
    await waitFor(() =>
      expect(document.getElementById("reconciliation-modal-reading-warnings")).toBeNull(),
    );
    expect(document.getElementById("reconciliation-modal-left-out-groups")).toBeNull();
  });

  it("FPA-022: lists two payments of the same fund and day apart", () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const alike = { fundLabel: "CPAM n° 931", paymentDate: "2026-10-05", statedTotal: 80000 };

    render(
      <ReadingWarningsNotice
        warnings={{
          mismatched: [
            { ...alike, linesSum: 60000 },
            { ...alike, linesSum: 40000 },
          ],
          unparsedCount: 0,
          samples: [],
        }}
      />,
    );

    expect(screen.getAllByRole("listitem")).toHaveLength(2);
    expect(logged).not.toHaveBeenCalled();
    logged.mockRestore();
  });
});
