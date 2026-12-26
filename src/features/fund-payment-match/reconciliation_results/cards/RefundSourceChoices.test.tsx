import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { AutoCorrection, LineRefundSources } from "@/bindings";
import { NO_SOURCES, refundSource, takenBackLine } from "../../shared/__fixtures__/refundSources";
import {
  buildNotFoundCorrection,
  buildNotFoundKey,
  buildRefundLinkCorrection,
  buildRefundLinkKey,
} from "../../shared/correctionPresenter";
import { NotFoundCard } from "./NotFoundCard";

vi.mock("../../gateway", () => ({ checkSplitIntoProcedures: vi.fn() }));

const line = takenBackLine(7);

function renderCard(refundSources: LineRefundSources, staged: [string, AutoCorrection][] = []) {
  const onAcceptCorrection = vi.fn();
  render(
    <NotFoundCard
      line={line}
      nearbyCandidates={[]}
      ssnHolder={null}
      refundSources={refundSources}
      acceptedKeys={new Set(staged.map(([key]) => key))}
      autoCorrections={new Map(staged)}
      onAcceptCorrection={onAcceptCorrection}
      onUnlink={vi.fn()}
    />,
  );
  return onAcceptCorrection;
}

describe("NotFoundCard — a negative line (FPA-241)", () => {
  it("FPA-S1: offers the exact source, and links the line to it", () => {
    const source = refundSource();
    const onAcceptCorrection = renderCard({ exact: [source], nearby: [] });

    expect(screen.getByText("Amount taken back by the fund")).toBeInTheDocument();
    const exact = screen.getByRole("list", {
      name: "Overpaid procedure (same patient, same amount)",
    });
    expect(within(exact).getByText("Claire EXEMPLE")).toBeInTheDocument();
    expect(within(exact).getByText(/Paid/)).toBeInTheDocument();
    fireEvent.click(within(exact).getByRole("button", { name: "Link this procedure" }));

    expect(onAcceptCorrection).toHaveBeenCalledWith("LinkRefund-7", {
      LinkRefund: { line, source_procedure_id: "paid-1" },
    });
  });

  it("FPA-S2: a nearby source is offered to check, with its gap", () => {
    renderCard({
      exact: [],
      nearby: [
        refundSource({ procedure_id: "more", received_amount: 80000, gap: 3200 }),
        refundSource({
          procedure_id: "less",
          received_amount: 70000,
          gap: -6800,
          payment_status: "IMPORT_FUND_PAID",
        }),
      ],
    });

    const nearby = screen.getByRole("list", { name: "Nearby procedures, to check" });
    expect(within(nearby).getByText(/3\.20.* more than the line/)).toBeInTheDocument();
    expect(within(nearby).getByText(/6\.80.* less than the line/)).toBeInTheDocument();
    expect(within(nearby).getByText(/Imported \(Fund\)/)).toBeInTheDocument();
  });

  it("FPA-244: only a source whose patient has another SSN says so", () => {
    const warning = "The statement's SSN differs from the one on the patient's record";
    renderCard({
      exact: [],
      nearby: [
        refundSource({ procedure_id: "none", ssn: null }),
        refundSource({ procedure_id: "other", ssn: "2860793000002", has_other_ssn: true }),
      ],
    });

    const [none, other] = screen.getAllByRole("listitem");
    expect(within(none as HTMLElement).queryByText(warning)).not.toBeInTheDocument();
    expect(within(other as HTMLElement).getByText(warning)).toBeInTheDocument();
  });

  it("FPA-040: with no source, the line is created with no link", () => {
    const onAcceptCorrection = renderCard(NO_SOURCES);

    expect(screen.getByText(/You can link this line later/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Create with no link" }));

    expect(onAcceptCorrection).toHaveBeenCalledWith(
      buildNotFoundKey(line),
      buildNotFoundCorrection(line),
    );
  });

  it("a linked line names its source and offers no other action", () => {
    const source = refundSource();
    renderCard({ exact: [source], nearby: [] }, [
      [buildRefundLinkKey(line), buildRefundLinkCorrection(line, source)],
    ]);

    expect(screen.getByText("Will be linked")).toBeInTheDocument();
    expect(screen.getByText("Overpaid procedure")).toBeInTheDocument();
    expect(screen.getByText("Claire EXEMPLE")).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });
});
