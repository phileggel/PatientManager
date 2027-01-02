import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AutoCorrection,
  DbMatch,
  NormalizedPdfLine,
  NotFoundCandidate,
  ReconciliationMatch,
  ReconciliationResult,
} from "@/bindings";
import * as gateway from "../gateway";
import { NO_SOURCES, takenBackIssue } from "../shared/__fixtures__/refundSources";
import { ReconciliationResultsView } from "./ReconciliationResults";

vi.mock("../gateway", () => ({ checkDistribution: vi.fn(), checkSplitIntoProcedures: vi.fn() }));

beforeEach(() => {
  vi.mocked(gateway.checkDistribution).mockResolvedValue({ success: true, data: true });
});

// Mock logger
vi.mock("@/infra/logger", () => ({
  logger: {
    debug: vi.fn(),
    info: vi.fn(),
    warn: vi.fn(),
    error: vi.fn(),
  },
}));

const mockPdfLine: NormalizedPdfLine = {
  line_index: 1,
  payment_date: "2025-02-10",
  invoice_number: "456",
  fund_name: "MGEN",
  patient_name: "AUTRE PATIENT",
  ssn: "9876543210987",
  nature: "SF",
  procedure_start_date: "2025-02-06",
  procedure_end_date: "2025-02-06",
  is_period: false,
  amount: 50000,
};

const defaultProps = {
  recap: { procedure_count: 0, total_amount: 0, payments: [] },
  acceptedKeys: new Set<string>(),
  autoCorrections: new Map(),
  onAcceptCorrection: vi.fn(),
  onStageCorrection: vi.fn(),
  onUnacceptCorrection: vi.fn(),
};

describe("ReconciliationResults interactions", () => {
  it("clicking Create procedure on NotFoundIssue calls onAcceptCorrection with CreateProcedure correction", async () => {
    const user = userEvent.setup();
    const onAcceptCorrection = vi.fn();

    const result: ReconciliationResult = {
      matches: [
        {
          type: "NotFoundIssue",
          data: {
            pdf_line: mockPdfLine,
            nearby_candidates: [],
            ssn_holder: null,
            refund_sources: NO_SOURCES,
          },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
        result={result}
        {...defaultProps}
        onAcceptCorrection={onAcceptCorrection}
      />,
    );

    await user.click(screen.getByRole("button", { name: /Create/ }));

    expect(onAcceptCorrection).toHaveBeenCalledWith("CreateProcedure-1", {
      CreateProcedure: {
        line_index: 1,
        ssn: "9876543210987",
        patient_name: "AUTRE PATIENT",
        procedure_date: "2025-02-06",
        billed_amount: 50000,
        pdf_fund_label: "MGEN",
      },
    });
  });

  it("PDM-056: with the split editor open, Enter does not create a procedure", async () => {
    const user = userEvent.setup();
    const onAcceptCorrection = vi.fn();
    const result: ReconciliationResult = {
      matches: [
        {
          type: "NotFoundIssue",
          data: {
            pdf_line: mockPdfLine,
            nearby_candidates: [],
            ssn_holder: null,
            refund_sources: NO_SOURCES,
          },
        } as ReconciliationMatch,
      ],
    };
    render(
      <ReconciliationResultsView
        result={result}
        {...defaultProps}
        onAcceptCorrection={onAcceptCorrection}
      />,
    );
    await user.click(screen.getByRole("button", { name: "Split into several procedures" }));

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));

    expect(onAcceptCorrection).not.toHaveBeenCalled();
  });

  it("clicking Correct on SingleMatchIssue FundMismatch calls onAcceptCorrection with FundMismatch correction", async () => {
    const user = userEvent.setup();
    const onAcceptCorrection = vi.fn();

    const dbMatch: DbMatch = {
      procedure_id: "proc-1",
      procedure_date: "2025-02-06",
      fund_id: "fund-other",
      amount: 50000,
      anomalies: ["FundMismatch"],
    };

    const result: ReconciliationResult = {
      matches: [
        {
          type: "SingleMatchIssue",
          data: { pdf_line: mockPdfLine, db_match: dbMatch },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
        result={result}
        {...defaultProps}
        onAcceptCorrection={onAcceptCorrection}
      />,
    );

    await user.click(screen.getByText(/Apply PDF fund/));

    expect(onAcceptCorrection).toHaveBeenCalledWith("FundMismatch-proc-1", {
      FundMismatch: {
        procedure_id: "proc-1",
        pdf_fund_label: "MGEN",
      },
    });
  });

  it("clicking correct button on SingleMatchIssue AmountMismatch applies PDF amount", async () => {
    const user = userEvent.setup();
    const onAcceptCorrection = vi.fn();

    const dbMatch: DbMatch = {
      procedure_id: "proc-1",
      procedure_date: "2025-02-06",
      fund_id: "fund-1",
      amount: 30000,
      anomalies: ["AmountMismatch"],
    };
    const pdfLine: NormalizedPdfLine = { ...mockPdfLine, amount: 50000 };

    const result: ReconciliationResult = {
      matches: [
        {
          type: "SingleMatchIssue",
          data: { pdf_line: pdfLine, db_match: dbMatch },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
        result={result}
        {...defaultProps}
        onAcceptCorrection={onAcceptCorrection}
      />,
    );

    await user.click(screen.getByText(/Apply PDF amount/));

    expect(onAcceptCorrection).toHaveBeenCalledWith("AmountMismatch-proc-1", {
      AmountMismatch: { procedure_id: "proc-1", pdf_amount: 50000 },
    });
  });

  it("PDM-056: with the link's confirmation open, Enter does not create a procedure", async () => {
    const user = userEvent.setup();
    const onAcceptCorrection = vi.fn();
    const candidate: NotFoundCandidate = {
      procedure_id: "proc-nearby",
      patient_name: "Julie Modèle",
      ssn: "2850000000002",
      procedure_date: "2025-02-06",
      fund_id: "fund-line",
      expected_payment_method: "FUND",
      amount: 50000,
      gap: 0,
      differences: [],
      is_other_patients: true,
    };
    const issue: ReconciliationMatch = {
      type: "NotFoundIssue",
      data: {
        pdf_line: mockPdfLine,
        refund_sources: NO_SOURCES,
        ssn_holder: { name: "Claire Exemple" },
        nearby_candidates: [candidate],
      },
    };
    render(
      <ReconciliationResultsView
        result={{ matches: [issue] }}
        {...defaultProps}
        onAcceptCorrection={onAcceptCorrection}
      />,
    );
    await user.click(screen.getByText(/Link this procedure/));

    fireEvent.keyDown(document.body, { key: "Enter" });

    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(onAcceptCorrection).not.toHaveBeenCalled();
  });

  it("clicking Link on NotFoundIssue with nearby candidate calls onAcceptCorrection with LinkProcedure", async () => {
    const user = userEvent.setup();
    const onAcceptCorrection = vi.fn();

    const result: ReconciliationResult = {
      matches: [
        {
          type: "NotFoundIssue",
          data: {
            pdf_line: mockPdfLine,
            refund_sources: NO_SOURCES,
            ssn_holder: null,
            nearby_candidates: [
              {
                procedure_id: "proc-nearby",
                patient_name: "AUTRE PATIENT",
                ssn: "9876543210000",
                procedure_date: "2025-02-06",
                fund_id: "fund-line",
                expected_payment_method: "FUND",
                amount: 50000,
                gap: 0,
                differences: [],
                is_other_patients: false,
              },
            ],
          },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
        result={result}
        {...defaultProps}
        onAcceptCorrection={onAcceptCorrection}
      />,
    );

    await user.click(screen.getByText(/Link this procedure/));

    // Key is line-scoped (#61): LinkProcedure-{line_index}-{procedure_id}.
    expect(onAcceptCorrection).toHaveBeenCalledWith("LinkProcedure-1-proc-nearby", {
      LinkProcedure: {
        line_index: 1,
        procedure_id: "proc-nearby",
        pdf_ssn: "9876543210987",
        pdf_fund_label: "MGEN",
        pdf_amount: 50000,
        payment_date: "2025-02-10",
      },
    });
  });

  it("a linked line shows as linked and offers no other action (#868)", async () => {
    const user = userEvent.setup();
    const onUnacceptCorrection = vi.fn();
    // mockPdfLine.line_index === 1 → the line-scoped accepted key.
    const acceptedKeys = new Set(["LinkProcedure-1-proc-nearby"]);

    const result: ReconciliationResult = {
      matches: [
        {
          type: "NotFoundIssue",
          data: {
            pdf_line: mockPdfLine,
            refund_sources: NO_SOURCES,
            ssn_holder: null,
            nearby_candidates: [
              {
                procedure_id: "proc-nearby",
                patient_name: "AUTRE PATIENT",
                ssn: "9876543210000",
                procedure_date: "2025-02-06",
                fund_id: "fund-line",
                expected_payment_method: "FUND",
                amount: 50000,
                gap: 0,
                differences: [],
                is_other_patients: false,
              },
            ],
          },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
        recap={defaultProps.recap}
        result={result}
        acceptedKeys={acceptedKeys}
        autoCorrections={new Map()}
        onAcceptCorrection={vi.fn()}
        onStageCorrection={vi.fn()}
        onUnacceptCorrection={onUnacceptCorrection}
      />,
    );

    expect(screen.getByText("Will be linked")).toBeInTheDocument();
    expect(document.querySelectorAll("[id^='fund-payment-match-']")).toHaveLength(0);

    await user.click(screen.getByText("Modify"));
    expect(onUnacceptCorrection.mock.calls.flat(2)).toContain("LinkProcedure-1-proc-nearby");
  });
});

describe("GroupMatchIssue — Validate distribution", () => {
  it("clicking Validate distribution calls onAcceptCorrection for each db_match", async () => {
    const user = userEvent.setup();
    const onAcceptCorrection = vi.fn();

    const dbMatch1: DbMatch = {
      procedure_id: "proc-1",
      procedure_date: "2025-02-06",
      fund_id: "fund-1",
      amount: 30000,
      anomalies: ["AmountMismatch"],
    };
    const dbMatch2: DbMatch = {
      procedure_id: "proc-2",
      procedure_date: "2025-02-06",
      fund_id: "fund-1",
      amount: 20000,
      anomalies: ["AmountMismatch"],
    };
    const pdfLine: NormalizedPdfLine = { ...mockPdfLine, amount: 50000 };

    const result: ReconciliationResult = {
      matches: [
        {
          type: "GroupMatchIssue",
          data: { pdf_line: pdfLine, db_matches: [dbMatch1, dbMatch2] },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
        result={result}
        {...defaultProps}
        onAcceptCorrection={onAcceptCorrection}
      />,
    );

    await waitFor(() => expect(screen.getByText(/Validate this distribution/)).toBeEnabled());
    await user.click(screen.getByText(/Validate this distribution/));

    expect(onAcceptCorrection).toHaveBeenCalledTimes(2);
    expect(onAcceptCorrection).toHaveBeenCalledWith("AmountMismatch-proc-1", {
      AmountMismatch: { procedure_id: "proc-1", pdf_amount: 30000 },
    });
    expect(onAcceptCorrection).toHaveBeenCalledWith("AmountMismatch-proc-2", {
      AmountMismatch: { procedure_id: "proc-2", pdf_amount: 20000 },
    });
  });
});

// The parent's corrections, kept as the reconciliation window keeps them.
function Statement({
  matches,
  onUnresolved,
}: {
  matches: ReconciliationMatch[];
  onUnresolved: (count: number) => void;
}) {
  const [corrections, setCorrections] = useState(new Map<string, AutoCorrection>());
  const [accepted, setAccepted] = useState(new Set<string>());
  const stage = (key: string, correction: AutoCorrection) =>
    setCorrections((prev) => new Map(prev).set(key, correction));
  return (
    <ReconciliationResultsView
      recap={defaultProps.recap}
      result={{ matches }}
      acceptedKeys={accepted}
      autoCorrections={corrections}
      onStageCorrection={stage}
      onAcceptCorrection={(key, correction) => {
        stage(key, correction);
        setAccepted((prev) => new Set(prev).add(key));
      }}
      onUnacceptCorrection={(keys) =>
        setAccepted((prev) => new Set([...prev].filter((key) => !keys.includes(key))))
      }
      onReportUnresolvedGroupCount={onUnresolved}
    />
  );
}

describe("an amount of a distribution that cannot be read (#1048)", () => {
  const procedure = (id: string): DbMatch => ({
    procedure_id: id,
    procedure_date: "2025-02-06",
    fund_id: "fund-other",
    amount: 40000,
    anomalies: ["FundMismatch"],
  });
  const group = (line_index: number, ids: string[]) =>
    ({
      type: "GroupMatchIssue",
      data: {
        pdf_line: { ...mockPdfLine, line_index, amount: 80000 },
        db_matches: ids.map(procedure),
      },
    }) as ReconciliationMatch;

  const amountOf = (id: string) => document.getElementById(`amount-${id}`) as HTMLInputElement;
  const validate = () =>
    document.getElementById("fund-payment-match-group-validate") as HTMLButtonElement | null;

  it("num_s4 an unreadable amount takes a validated distribution back", async () => {
    const user = userEvent.setup();
    const onUnresolved = vi.fn();
    render(<Statement matches={[group(1, ["a", "b"])]} onUnresolved={onUnresolved} />);
    await waitFor(() => expect(validate()).toBeEnabled());
    await user.click(validate() as HTMLButtonElement);
    await waitFor(() => expect(onUnresolved).toHaveBeenLastCalledWith(0));

    // Pasted: typed letter by letter, 12 would be read on the way.
    await user.clear(amountOf("a"));
    expect(onUnresolved).toHaveBeenLastCalledWith(1);
    await user.click(amountOf("a"));
    await user.paste("12abc");

    expect(screen.getByText("Enter a valid amount.")).toBeInTheDocument();
    expect(amountOf("a")).toHaveValue("12abc");
    expect(onUnresolved).toHaveBeenLastCalledWith(1);
    expect(screen.queryByText("Resolved")).not.toBeInTheDocument();
    expect(validate()).toBeDisabled();

    await user.clear(amountOf("a"));
    await user.type(amountOf("a"), "40");
    expect(screen.queryByText("Enter a valid amount.")).not.toBeInTheDocument();
    await waitFor(() => expect(onUnresolved).toHaveBeenLastCalledWith(0));
  });

  it("NUM-014: the other amounts adding up do not make the distribution valid", async () => {
    const user = userEvent.setup();
    const onUnresolved = vi.fn();
    render(<Statement matches={[group(1, ["a", "b"])]} onUnresolved={onUnresolved} />);

    await user.clear(amountOf("a"));
    await user.clear(amountOf("b"));
    await user.type(amountOf("b"), "80");

    expect(validate()).toBeDisabled();
    expect(onUnresolved).toHaveBeenLastCalledWith(1);
  });

  it("NUM-014: the amount is still asked for after another card was shown", async () => {
    const user = userEvent.setup();
    render(
      <Statement matches={[group(1, ["a", "b"]), group(2, ["c", "d"])]} onUnresolved={vi.fn()} />,
    );
    await user.clear(amountOf("a"));
    await user.type(amountOf("a"), "12abc");
    await user.click(document.getElementById("reconciliation-results-next") as HTMLElement);
    expect(screen.queryByText("Enter a valid amount.")).not.toBeInTheDocument();
    await user.click(document.getElementById("reconciliation-results-go-to-gm-a-b") as HTMLElement);

    expect(screen.getByText("Enter a valid amount.")).toBeInTheDocument();
    expect(amountOf("a")).toHaveValue("");
  });
});

describe("PDM-062 — un-handle a resolved anomaly", () => {
  it("shows Undo on a resolved issue and clears all of that issue's correction keys", async () => {
    const user = userEvent.setup();
    const onUnacceptCorrection = vi.fn();

    // FundMismatch already accepted + amounts equal → the issue is resolved.
    const dbMatch: DbMatch = {
      procedure_id: "proc-1",
      procedure_date: "2025-02-06",
      fund_id: "fund-other",
      amount: 50000,
      anomalies: ["FundMismatch"],
    };
    const result: ReconciliationResult = {
      matches: [
        {
          type: "SingleMatchIssue",
          data: { pdf_line: mockPdfLine, db_match: dbMatch },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
        recap={defaultProps.recap}
        result={result}
        acceptedKeys={new Set(["FundMismatch-proc-1"])}
        autoCorrections={new Map()}
        onAcceptCorrection={vi.fn()}
        onStageCorrection={vi.fn()}
        onUnacceptCorrection={onUnacceptCorrection}
      />,
    );

    await user.click(screen.getByText("Modify"));

    expect(onUnacceptCorrection).toHaveBeenCalledWith([
      "FundMismatch-proc-1",
      "DisputeAmount-proc-1",
    ]);
  });

  it("does not show Undo while the issue is unresolved", () => {
    const dbMatch: DbMatch = {
      procedure_id: "proc-1",
      procedure_date: "2025-02-06",
      fund_id: "fund-other",
      amount: 50000,
      anomalies: ["FundMismatch"],
    };
    const result: ReconciliationResult = {
      matches: [
        {
          type: "SingleMatchIssue",
          data: { pdf_line: mockPdfLine, db_match: dbMatch },
        } as ReconciliationMatch,
      ],
    };

    render(<ReconciliationResultsView result={result} {...defaultProps} />);

    expect(screen.queryByText("Modify")).toBeNull();
  });
});

// PDM-050, PDM-053 to PDM-055 (ticket #420): what Enter does on each card kind.
describe("ReconciliationResults — Enter on each card kind (PDM-050, PDM-053 to PDM-055)", () => {
  const pressEnter = () =>
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    });
  const amountMatch: DbMatch = {
    procedure_id: "proc-1",
    procedure_date: "2025-02-06",
    fund_id: "fund-1",
    amount: 60000,
    anomalies: ["AmountMismatch"],
  };
  const notFound = (line_index: number) =>
    ({
      type: "NotFoundIssue",
      data: {
        pdf_line: { ...mockPdfLine, line_index },
        nearby_candidates: [],
        ssn_holder: null,
        refund_sources: NO_SOURCES,
      },
    }) as ReconciliationMatch;
  const renderWith = (matches: ReconciliationMatch[], props: Partial<typeof defaultProps> = {}) => {
    const onAcceptCorrection = vi.fn();
    render(
      <ReconciliationResultsView
        result={{ matches }}
        {...defaultProps}
        onAcceptCorrection={onAcceptCorrection}
        {...props}
      />,
    );
    return onAcceptCorrection;
  };

  it("stages a CreateProcedure on a not-found card", () => {
    const onAcceptCorrection = renderWith([notFound(1)]);

    pressEnter();

    expect(onAcceptCorrection).toHaveBeenCalledWith("CreateProcedure-1", expect.anything());
  });

  it("FPA-S7: leaves the choice on a negative line with a source to offer", () => {
    const onAcceptCorrection = renderWith([takenBackIssue(1)]);

    pressEnter();

    expect(onAcceptCorrection).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Link this procedure" })).toBeInTheDocument();
  });

  it("creates with no link on a negative line with no source to offer", () => {
    const onAcceptCorrection = renderWith([takenBackIssue(1, NO_SOURCES)]);

    pressEnter();

    expect(onAcceptCorrection).toHaveBeenCalledWith("CreateProcedure-1", expect.anything());
  });

  it("applies the amount correction, never the dispute, on a SingleMatch card", () => {
    const onAcceptCorrection = renderWith([
      { type: "SingleMatchIssue", data: { pdf_line: mockPdfLine, db_match: amountMatch } },
    ]);

    pressEnter();

    expect(onAcceptCorrection).toHaveBeenCalledTimes(1);
    expect(onAcceptCorrection).toHaveBeenCalledWith("AmountMismatch-proc-1", expect.anything());
  });

  it("PDM-050: corrects the first difference the card shows", () => {
    const onAcceptCorrection = renderWith([
      {
        type: "SingleMatchIssue",
        data: {
          pdf_line: mockPdfLine,
          db_match: { ...amountMatch, anomalies: ["FundMismatch", "AmountMismatch"] },
        },
      },
    ]);

    pressEnter();

    expect(onAcceptCorrection.mock.calls.map(([key]) => key)).toEqual(["FundMismatch-proc-1"]);
  });

  it("skips an anomaly already handled and stages the next one on a SingleMatch card", () => {
    const onAcceptCorrection = renderWith(
      [
        {
          type: "SingleMatchIssue",
          data: {
            pdf_line: mockPdfLine,
            db_match: { ...amountMatch, anomalies: ["AmountMismatch", "FundMismatch"] },
          },
        },
      ],
      { acceptedKeys: new Set(["DisputeAmount-proc-1"]) },
    );

    pressEnter();

    expect(onAcceptCorrection).toHaveBeenCalledTimes(1);
    expect(onAcceptCorrection).toHaveBeenCalledWith("FundMismatch-proc-1", expect.anything());
  });

  it("does nothing on an unresolved GroupMatch card", () => {
    const onAcceptCorrection = renderWith([
      {
        type: "GroupMatchIssue",
        data: {
          pdf_line: mockPdfLine,
          db_matches: [amountMatch, { ...amountMatch, procedure_id: "proc-2" }],
        },
      },
      notFound(2),
    ]);

    pressEnter();

    expect(onAcceptCorrection).not.toHaveBeenCalled();
    expect(screen.getByText("Anomaly 1 of 2")).toBeInTheDocument();
  });

  it("moves to the next anomaly on a TooManyMatch card", () => {
    const onAcceptCorrection = renderWith([
      { type: "TooManyMatchIssue", data: { pdf_line: mockPdfLine, candidate_ids: ["a", "b"] } },
      notFound(2),
    ]);

    pressEnter();

    expect(onAcceptCorrection).not.toHaveBeenCalled();
    expect(screen.getByText("Anomaly 2 of 2")).toBeInTheDocument();
  });

  it("moves to the next anomaly on an already-resolved card", () => {
    const onAcceptCorrection = renderWith([notFound(1), notFound(2)], {
      acceptedKeys: new Set(["CreateProcedure-1"]),
    });

    pressEnter();

    expect(onAcceptCorrection).not.toHaveBeenCalled();
    expect(screen.getByText("Anomaly 2 of 2")).toBeInTheDocument();
  });

  it("does nothing on the last card", () => {
    const onAcceptCorrection = renderWith([notFound(1), notFound(2)], {
      acceptedKeys: new Set(["CreateProcedure-1", "CreateProcedure-2"]),
    });
    pressEnter();
    expect(screen.getByText("Anomaly 2 of 2")).toBeInTheDocument();

    pressEnter();

    expect(onAcceptCorrection).not.toHaveBeenCalled();
    expect(screen.getByText("Anomaly 2 of 2")).toBeInTheDocument();
  });
});

describe("a statement with no issue (#1274)", () => {
  it("says what its validation will record, payment by payment", () => {
    const recap = {
      procedure_count: 4,
      total_amount: 255000,
      payments: [
        {
          fund_label: "CPAM n° 931",
          payment_date: "2026-12-14",
          procedure_count: 3,
          total_amount: 165000,
        },
        { fund_label: "MGEN", payment_date: "2026-12-15", procedure_count: 1, total_amount: 90000 },
      ],
    };
    render(<ReconciliationResultsView {...defaultProps} result={{ matches: [] }} recap={recap} />);

    expect(document.getElementById("reconciliation-results-recap")).toHaveTextContent(
      /^4 procedures · .*255\.00/,
    );
    const payments = screen.getAllByRole("listitem");
    expect(payments).toHaveLength(2);
    expect(payments[0]).toHaveTextContent(/^CPAM n° 931 · 14\/12\/2026 · 3 procedures · .*165\.00/);
    expect(payments[1]).toHaveTextContent(/^MGEN · 15\/12\/2026 · 1 procedure · .*90\.00/);
  });
});
