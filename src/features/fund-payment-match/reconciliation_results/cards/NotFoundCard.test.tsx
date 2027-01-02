import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { AutoCorrection, NormalizedPdfLine, NotFoundCandidate } from "@/bindings";
import { NO_SOURCES } from "../../shared/__fixtures__/refundSources";
import { buildNotFoundKey } from "../../shared/correctionPresenter";
import { NotFoundCard } from "./NotFoundCard";

vi.mock("../../gateway", () => ({ checkSplitIntoProcedures: vi.fn() }));

const line: NormalizedPdfLine = {
  line_index: 4,
  payment_date: "2026-10-05",
  invoice_number: "F-1",
  fund_name: "CPAM 931",
  patient_name: "DOE JOHN",
  ssn: "1234567890123",
  nature: "SEANCE",
  procedure_start_date: "2026-09-01",
  procedure_end_date: "2026-09-30",
  is_period: true,
  amount: 135000,
};

const baseProps = {
  line,
  nearbyCandidates: [],
  ssnHolder: null,
  refundSources: NO_SOURCES,
  acceptedKeys: new Set<string>(),
  autoCorrections: new Map<string, AutoCorrection>(),
  onAcceptCorrection: vi.fn(),
  onUnlink: vi.fn(),
};

const nearby: NotFoundCandidate = {
  procedure_id: "p-near",
  patient_name: "Claire Exemple",
  ssn: "",
  procedure_date: "2026-09-02",
  fund_id: "fund-line",
  expected_payment_method: "FUND",
  amount: 135000,
  gap: 0,
  differences: [],
  is_other_patients: false,
};

describe("NotFoundCard — nearby procedures", () => {
  it("fpa_161 the heading says nothing of whose they are (#1314)", () => {
    const ofTheLinesPatient = { ...nearby, procedure_id: "p-own", ssn: line.ssn };
    render(<NotFoundCard {...baseProps} nearbyCandidates={[ofTheLinesPatient, nearby]} />);

    expect(screen.getByText("Nearby procedures")).toBeInTheDocument();
  });
});

describe("NotFoundCard — split into procedures", () => {
  it("PDM-070: offers the split beside the single creation, and opens the editor in the card", () => {
    render(<NotFoundCard {...baseProps} nearbyCandidates={[nearby]} />);
    expect(screen.getByText("Claire Exemple")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Split into several procedures" }));

    expect(screen.getByRole("button", { name: "Validate the split" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Create/ })).not.toBeInTheDocument();
    expect(screen.queryByText("Claire Exemple")).not.toBeInTheDocument();
  });

  it("PDM-099: an accepted split says how many procedures it will create", () => {
    const key = buildNotFoundKey(line);
    const split: AutoCorrection = {
      SplitIntoProcedures: {
        line,
        parts: [
          { procedure_date: "2026-09-04", billed_amount: 45000 },
          { procedure_date: "2026-09-11", billed_amount: 90000 },
        ],
      },
    };

    render(
      <NotFoundCard
        {...baseProps}
        acceptedKeys={new Set([key])}
        autoCorrections={new Map([[key, split]])}
      />,
    );

    expect(screen.getByText("2 procedures will be created")).toBeInTheDocument();
  });

  it("PDM-099: a split of one part reads in the singular", () => {
    const key = buildNotFoundKey(line);
    const split: AutoCorrection = {
      SplitIntoProcedures: {
        line,
        parts: [{ procedure_date: "2026-09-04", billed_amount: 135000 }],
      },
    };
    render(
      <NotFoundCard
        {...baseProps}
        acceptedKeys={new Set([key])}
        autoCorrections={new Map([[key, split]])}
      />,
    );
    expect(screen.getByText("1 procedure will be created")).toBeInTheDocument();
  });

  it("PDM-064: a card resolved another way closes its open editor", () => {
    const key = buildNotFoundKey(line);
    const { rerender } = render(<NotFoundCard {...baseProps} />);
    fireEvent.click(screen.getByRole("button", { name: "Split into several procedures" }));

    rerender(
      <NotFoundCard
        {...baseProps}
        acceptedKeys={new Set([key])}
        autoCorrections={
          new Map([
            [
              key,
              {
                CreateProcedure: {
                  line_index: 0,
                  ssn: line.ssn,
                  patient_name: line.patient_name,
                  procedure_date: line.procedure_start_date,
                  billed_amount: line.amount,
                  pdf_fund_label: line.fund_name,
                },
              },
            ],
          ])
        }
      />,
    );
    rerender(<NotFoundCard {...baseProps} />);

    expect(screen.queryByRole("button", { name: "Validate the split" })).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Split into several procedures" }),
    ).toBeInTheDocument();
  });

  it("PDM-071: a check that accepts the split stages it under the line's key", async () => {
    const gateway = await import("../../gateway");
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({ success: true, data: null });
    const onAcceptCorrection = vi.fn();
    render(<NotFoundCard {...baseProps} onAcceptCorrection={onAcceptCorrection} />);
    fireEvent.click(screen.getByRole("button", { name: "Split into several procedures" }));

    fireEvent.click(screen.getByRole("button", { name: "Validate the split" }));

    await vi.waitFor(() =>
      expect(onAcceptCorrection).toHaveBeenCalledWith(buildNotFoundKey(line), {
        SplitIntoProcedures: {
          line,
          parts: [{ procedure_date: line.procedure_start_date, billed_amount: null }],
        },
      }),
    );
  });

  it("PDM-072: Cancel closes the editor and tells the parent", () => {
    const onBusyChange = vi.fn();
    render(<NotFoundCard {...baseProps} onBusyChange={onBusyChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Split into several procedures" }));
    expect(onBusyChange).toHaveBeenLastCalledWith(true);

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("button", { name: "Validate the split" })).not.toBeInTheDocument();
    expect(onBusyChange).toHaveBeenLastCalledWith(false);
  });

  it.each([
    ["PDM-101", "DateEmpty", "Enter the procedure date."],
    ["PDM-101", "DateInvalid", "Enter a valid date."],
    ["PDM-102", "AmountWrongSign", "Enter an amount of the line's sign, not zero."],
  ] as const)("%s: %s is said on its row", async (_, reason, text) => {
    const gateway = await import("../../gateway");
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
      success: false,
      error: { code: "SplitInvalid", reasons: [], parts: [[reason]] },
    });
    render(<NotFoundCard {...baseProps} />);
    fireEvent.click(screen.getByRole("button", { name: "Split into several procedures" }));

    fireEvent.click(screen.getByRole("button", { name: "Validate the split" }));

    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it("PDM-076: a refused split shows its translated messages in the editor", async () => {
    const gateway = await import("../../gateway");
    vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
      success: false,
      error: { code: "SplitInvalid", reasons: ["TotalMismatch"], parts: [["DateOutOfRange"]] },
    });
    render(<NotFoundCard {...baseProps} />);
    fireEvent.click(screen.getByRole("button", { name: "Split into several procedures" }));

    fireEvent.click(screen.getByRole("button", { name: "Validate the split" }));

    expect(
      await screen.findByText("The amounts do not add up to the line's amount."),
    ).toBeInTheDocument();
    expect(screen.getByText("The date must be within the line's period.")).toBeInTheDocument();
  });
});

describe("NotFoundCard — link to another patient's procedure (FPA-247)", () => {
  const julies: NotFoundCandidate = {
    procedure_id: "p-julie",
    patient_name: "Julie Modèle",
    ssn: "2850000000002",
    procedure_date: "2026-09-14",
    fund_id: "fund-line",
    expected_payment_method: "FUND",
    amount: 60000,
    gap: 0,
    differences: [],
    is_other_patients: true,
  };
  const claire = { name: "Claire Exemple" };
  const linkOf = (candidate: NotFoundCandidate) => [
    `LinkProcedure-4-${candidate.procedure_id}`,
    {
      LinkProcedure: {
        line_index: 4,
        procedure_id: candidate.procedure_id,
        pdf_ssn: line.ssn,
        pdf_fund_label: line.fund_name,
        pdf_amount: line.amount,
        payment_date: line.payment_date,
      },
    },
  ];

  function renderCard(props: Partial<Parameters<typeof NotFoundCard>[0]>) {
    const onAcceptCorrection = vi.fn();
    const onBusyChange = vi.fn();
    render(
      <NotFoundCard
        {...baseProps}
        nearbyCandidates={[julies]}
        onAcceptCorrection={onAcceptCorrection}
        onBusyChange={onBusyChange}
        {...props}
      />,
    );
    return { onAcceptCorrection, onBusyChange };
  }
  const clickLink = () =>
    fireEvent.click(screen.getByRole("button", { name: "Link this procedure" }));

  it("FPA-S18: names both patients, and links once confirmed", () => {
    const { onAcceptCorrection, onBusyChange } = renderCard({ ssnHolder: claire });

    clickLink();

    const dialog = screen.getByRole("dialog", { name: "Link another patient's procedure?" });
    expect(dialog).toHaveTextContent(
      "The SSN of this line is Claire Exemple's. Julie Modèle's procedure will be linked to this line, but their record will not take this SSN.",
    );
    expect(onAcceptCorrection).not.toHaveBeenCalled();
    expect(onBusyChange).toHaveBeenLastCalledWith(true);

    fireEvent.click(within(dialog).getByRole("button", { name: "Link this procedure" }));

    expect(onAcceptCorrection.mock.calls).toEqual([linkOf(julies)]);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(onBusyChange).toHaveBeenLastCalledWith(false);
  });

  it("links nothing when cancelled", () => {
    const { onAcceptCorrection } = renderCard({ ssnHolder: claire });
    clickLink();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onAcceptCorrection).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Link this procedure" })).toBeInTheDocument();
  });

  it("says it without the names the records do not have", () => {
    renderCard({
      ssnHolder: { name: null },
      nearbyCandidates: [{ ...julies, patient_name: "" }],
    });

    clickLink();

    expect(screen.getByRole("dialog")).toHaveTextContent(
      "The SSN of this line is another patient's, whose record has no name. This procedure will be linked to this line, but its patient's record will not take this SSN.",
    );
  });

  it("FPA-S19: asks nothing when nobody holds the SSN", () => {
    const nobodys = { ...julies, is_other_patients: false };
    const { onAcceptCorrection } = renderCard({ ssnHolder: null, nearbyCandidates: [nobodys] });

    clickLink();

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(onAcceptCorrection.mock.calls).toEqual([linkOf(julies)]);
  });

  it("asks nothing when the procedure's patient holds the SSN too", () => {
    const own = { ...julies, ssn: line.ssn, is_other_patients: false };
    const { onAcceptCorrection } = renderCard({ ssnHolder: claire, nearbyCandidates: [own] });

    clickLink();

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(onAcceptCorrection.mock.calls).toEqual([linkOf(own)]);
  });
});

describe("NotFoundCard — the payment a nearby procedure waits for (FPA-161)", () => {
  const waiting: NotFoundCandidate = {
    procedure_id: "p-hugo",
    patient_name: "Hugo Exemple",
    ssn: "1850000000003",
    procedure_date: "2026-09-14",
    fund_id: null,
    expected_payment_method: "FUND",
    amount: 135000,
    gap: 0,
    differences: [],
    is_other_patients: false,
  };

  it.each([
    ["CHECK", "Expected by check"],
    ["BANK_CARD", "Expected by card"],
    ["CASH", "Expected in cash"],
  ] as const)("says %s as %s", (method, text) => {
    render(
      <NotFoundCard
        {...baseProps}
        nearbyCandidates={[{ ...waiting, expected_payment_method: method }]}
      />,
    );
    expect(screen.getByText(text)).toBeInTheDocument();
  });

  it("says nothing of one the fund is to pay", () => {
    render(<NotFoundCard {...baseProps} nearbyCandidates={[waiting]} />);
    expect(screen.getByText("Hugo Exemple")).toBeInTheDocument();
    expect(screen.queryByText(/^Expected/)).not.toBeInTheDocument();
  });
});
