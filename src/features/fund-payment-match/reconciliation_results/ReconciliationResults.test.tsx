import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  DbMatch,
  NormalizedPdfLine,
  ReconciliationMatch,
  ReconciliationResult,
} from "@/bindings";
import { NO_SOURCES, takenBackIssue } from "../shared/__fixtures__/refundSources";
import { countTotalAnomalies } from "../shared/utils";
import { ReconciliationResultsView } from "./ReconciliationResults";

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
          data: { pdf_line: mockPdfLine, nearby_candidates: [], refund_sources: NO_SOURCES },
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
        ssn: "9876543210987",
        patient_name: "AUTRE PATIENT",
        procedure_date: "2025-02-06",
        payment_date: "2025-02-10",
        billed_amount: 50000,
        pdf_fund_label: "MGEN",
      },
    });
  });

  it("FPA-251: with the split editor open, Enter does not create a procedure", async () => {
    const user = userEvent.setup();
    const onAcceptCorrection = vi.fn();
    const result: ReconciliationResult = {
      matches: [
        {
          type: "NotFoundIssue",
          data: { pdf_line: mockPdfLine, nearby_candidates: [], refund_sources: NO_SOURCES },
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
            nearby_candidates: [
              {
                procedure_id: "proc-nearby",
                patient_name: "AUTRE PATIENT",
                ssn: "9876543210000",
                procedure_date: "2025-02-06",
                amount: 50000,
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
        procedure_id: "proc-nearby",
        pdf_ssn: "9876543210987",
        pdf_fund_label: "MGEN",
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
            nearby_candidates: [
              {
                procedure_id: "proc-nearby",
                patient_name: "AUTRE PATIENT",
                ssn: "9876543210000",
                procedure_date: "2025-02-06",
                amount: 50000,
              },
            ],
          },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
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

  it("candidate stays available when the SAME procedure was linked for ANOTHER line (#61)", () => {
    // The same procedure linked under a DIFFERENT line (index 0) must NOT
    // suppress this line's (index 1) proposal — the core #61 regression.
    const acceptedKeys = new Set(["LinkProcedure-0-proc-nearby"]);

    const result: ReconciliationResult = {
      matches: [
        {
          type: "NotFoundIssue",
          data: {
            pdf_line: mockPdfLine, // line_index 1
            refund_sources: NO_SOURCES,
            nearby_candidates: [
              {
                procedure_id: "proc-nearby",
                patient_name: "AUTRE PATIENT",
                ssn: "9876543210000",
                procedure_date: "2025-02-06",
                amount: 50000,
              },
            ],
          },
        } as ReconciliationMatch,
      ],
    };

    render(
      <ReconciliationResultsView
        result={result}
        acceptedKeys={acceptedKeys}
        autoCorrections={new Map()}
        onAcceptCorrection={vi.fn()}
        onStageCorrection={vi.fn()}
        onUnacceptCorrection={vi.fn()}
      />,
    );

    // Still offered: the link under line 0 does not resolve line 1.
    expect(screen.queryByText(/Link this procedure/)).not.toBeNull();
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

describe("FPA-460 — un-handle a resolved anomaly", () => {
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

describe("countTotalAnomalies", () => {
  it("counts anomalies from all issue types", () => {
    const pdfLine: NormalizedPdfLine = {
      line_index: 0,
      payment_date: "2025-02-10",
      invoice_number: "123",
      fund_name: "CPAM n° 931",
      patient_name: "Test",
      ssn: "1234567890123",
      nature: "SF",
      procedure_start_date: "2025-02-05",
      procedure_end_date: "2025-02-05",
      is_period: false,
      amount: 100.0,
    };

    const dbMatchWithAnomalies: DbMatch = {
      procedure_id: "proc-1",
      procedure_date: "2025-02-05",
      fund_id: "fund-1",
      amount: 100.0,
      anomalies: ["AmountMismatch", "DateMismatch"],
    };

    const result: ReconciliationResult = {
      matches: [
        {
          type: "SingleMatchIssue",
          data: { pdf_line: pdfLine, db_match: dbMatchWithAnomalies },
        } as ReconciliationMatch,
        {
          type: "NotFoundIssue",
          data: { pdf_line: pdfLine, nearby_candidates: [], refund_sources: NO_SOURCES },
        } as ReconciliationMatch,
        {
          type: "TooManyMatchIssue",
          data: { pdf_line: pdfLine, candidate_ids: ["id1", "id2"] },
        } as ReconciliationMatch,
      ],
    };

    expect(countTotalAnomalies(result)).toBe(3);
  });

  it("returns 0 when only perfect matches", () => {
    const pdfLine: NormalizedPdfLine = {
      line_index: 0,
      payment_date: "2025-02-10",
      invoice_number: "123",
      fund_name: "CPAM n° 931",
      patient_name: "Test",
      ssn: "1234567890123",
      nature: "SF",
      procedure_start_date: "2025-02-05",
      procedure_end_date: "2025-02-05",
      is_period: false,
      amount: 100.0,
    };

    const dbMatch: DbMatch = {
      procedure_id: "proc-1",
      procedure_date: "2025-02-05",
      fund_id: "fund-1",
      amount: 100.0,
      anomalies: [],
    };

    const result: ReconciliationResult = {
      matches: [
        {
          type: "PerfectSingleMatch",
          data: { pdf_line: pdfLine, db_match: dbMatch },
        } as ReconciliationMatch,
      ],
    };

    expect(countTotalAnomalies(result)).toBe(0);
  });
});

// FPA-440A to FPA-440D (ticket #420): what Enter does on each card kind.
describe("ReconciliationResults — Enter on each card kind (FPA-440)", () => {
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
