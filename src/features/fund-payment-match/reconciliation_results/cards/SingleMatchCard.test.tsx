import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { DbMatch, NormalizedPdfLine } from "@/bindings";
import { SingleMatchCard } from "./SingleMatchCard";

const pdfLine: NormalizedPdfLine = {
  line_index: 1,
  payment_date: "2026-01-15",
  invoice_number: "INV-1",
  fund_name: "CPAM 75",
  patient_name: "DOE JOHN",
  ssn: "1234567890123",
  nature: "SF",
  procedure_start_date: "2026-01-15",
  procedure_end_date: "2026-01-15",
  is_period: false,
  amount: 5000,
};

const dbMatchDateMismatch: DbMatch = {
  procedure_id: "proc-1",
  procedure_date: "2026-01-14",
  fund_id: "fund-1",
  amount: 5000,
  anomalies: ["DateMismatch"],
};

const dbMatchAmountMismatch: DbMatch = {
  procedure_id: "proc-2",
  procedure_date: "2026-01-15",
  fund_id: "fund-1",
  amount: 7500,
  anomalies: ["AmountMismatch"],
};

const baseProps = {
  pdfLine,
  acceptedKeys: new Set<string>(),
  autoCorrections: new Map(),
  onAcceptCorrection: vi.fn(),
};

describe("SingleMatchCard — DateMismatch comparison row", () => {
  it("renders both PDF and DB dates as locale-aware short dates, never raw ISO", () => {
    render(<SingleMatchCard {...baseProps} dbMatch={dbMatchDateMismatch} />);

    // Locale-aware output (en-GB at test setup → dd/mm/yyyy). The PDF date
    // also appears in the PdfSummary header, so it can show up twice.
    expect(screen.getAllByText("15/01/2026").length).toBeGreaterThan(0);
    expect(screen.getByText("14/01/2026")).toBeInTheDocument();

    // No raw ISO leaks
    expect(screen.queryByText("2026-01-15")).not.toBeInTheDocument();
    expect(screen.queryByText("2026-01-14")).not.toBeInTheDocument();
  });

  it("writes both ends of a period, in the summary and in the row", () => {
    const period = { ...pdfLine, procedure_end_date: "2026-01-20", is_period: true };
    render(<SingleMatchCard {...baseProps} pdfLine={period} dbMatch={dbMatchDateMismatch} />);

    expect(screen.getAllByText("15/01/2026 to 20/01/2026")).toHaveLength(2);
  });
});

describe("SingleMatchCard — AmountMismatch comparison row", () => {
  it("renders both PDF and DB amounts as locale-aware currency, never raw thousandths or bare numbers", () => {
    render(<SingleMatchCard {...baseProps} dbMatch={dbMatchAmountMismatch} />);

    // en-GB at test setup → "€5.00" / "€7.50". The PDF amount also appears
    // in the PdfSummary header, so it can show up twice.
    expect(screen.getAllByText("€5.00").length).toBeGreaterThan(0);
    expect(screen.getByText("€7.50")).toBeInTheDocument();

    // No raw thousandths or bare-number leaks
    expect(screen.queryByText("5000")).not.toBeInTheDocument();
    expect(screen.queryByText("7500")).not.toBeInTheDocument();
    expect(screen.queryByText("5.00 €")).not.toBeInTheDocument();
    expect(screen.queryByText("7.50 €")).not.toBeInTheDocument();
  });
});

// PDM-021 (#392): the card offers the amount correction or the dispute, never both
// once one is staged; a second anomaly keeps the card unresolved.
describe("SingleMatchCard — correct or dispute, not both (PDM-021)", () => {
  const dbMatch: DbMatch = {
    ...dbMatchAmountMismatch,
    anomalies: ["AmountMismatch", "DateMismatch"],
  };

  it.each([
    [
      "the dispute",
      "DisputeAmount-proc-2",
      { DisputeAmount: { procedure_id: "proc-2", paid_amount: 5000 } },
    ],
    [
      "the amount correction",
      "AmountMismatch-proc-2",
      { AmountMismatch: { procedure_id: "proc-2", pdf_amount: 5000 } },
    ],
  ] as const)("offers neither once %s is staged", (_, key, correction) => {
    render(
      <SingleMatchCard
        {...baseProps}
        dbMatch={dbMatch}
        acceptedKeys={new Set([key])}
        autoCorrections={new Map([[key, correction]])}
      />,
    );

    expect(screen.queryByRole("button", { name: /apply pdf amount/i })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /dispute/i })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /date/i })).toBeInTheDocument();
  });

  it("offers both while neither is staged", () => {
    render(<SingleMatchCard {...baseProps} dbMatch={dbMatch} />);

    expect(screen.getByRole("button", { name: /apply pdf amount/i })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /dispute/i })).toBeInTheDocument();
  });
});

// PDM-021 (ticket #424): a dispute is offered only when the fund paid less than billed.
describe("SingleMatchCard — dispute only when paid less (PDM-021)", () => {
  it("ticket #424: offers the correction, not the dispute, when the PDF amount is above the billed one", () => {
    render(<SingleMatchCard {...baseProps} dbMatch={{ ...dbMatchAmountMismatch, amount: 2500 }} />);

    expect(screen.getByRole("button", { name: /apply pdf amount/i })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /dispute/i })).not.toBeInTheDocument();
  });
});

// PDM-021 (ticket #464): disputing stages a dispute whose paid amount is the PDF amount.
describe("SingleMatchCard — what a dispute stages (PDM-021)", () => {
  it("stages a dispute of the PDF amount, and no amount correction", () => {
    const onAcceptCorrection = vi.fn();
    render(
      <SingleMatchCard
        {...baseProps}
        onAcceptCorrection={onAcceptCorrection}
        dbMatch={dbMatchAmountMismatch}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /dispute/i }));

    expect(onAcceptCorrection).toHaveBeenCalledTimes(1);
    expect(onAcceptCorrection).toHaveBeenCalledWith("DisputeAmount-proc-2", {
      DisputeAmount: { procedure_id: "proc-2", paid_amount: 5000 },
    });
  });
});

describe("SingleMatchCard — a date or a fund corrected (PDM-020)", () => {
  it.each([
    [
      "DateMismatch",
      "Apply PDF date",
      { DateMismatch: { procedure_id: "proc-2", pdf_date: pdfLine.procedure_start_date } },
    ],
    [
      "FundMismatch",
      "Apply PDF fund",
      { FundMismatch: { procedure_id: "proc-2", pdf_fund_label: pdfLine.fund_name } },
    ],
  ] as const)("%s takes the statement's value", (anomaly, button, correction) => {
    const onAcceptCorrection = vi.fn();
    render(
      <SingleMatchCard
        {...baseProps}
        onAcceptCorrection={onAcceptCorrection}
        dbMatch={{ ...dbMatchAmountMismatch, anomalies: [anomaly] }}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: button }));

    expect(onAcceptCorrection.mock.calls).toEqual([[`${anomaly}-proc-2`, correction]]);
  });
});
