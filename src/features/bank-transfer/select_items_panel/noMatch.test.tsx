import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { makeDirectPaymentCandidate, makeFundGroupCandidate } from "@/tests/bank.factory";
import * as directGateway from "../direct_payment/gateway";
import * as gateway from "../gateway";
import { SelectFundGroupsPanel } from "./SelectFundGroupsPanel";
import { SelectProceduresPanel } from "./SelectProceduresPanel";

vi.mock("../gateway");
vi.mock("../direct_payment/gateway");

const NONE: string[] = [];
const procedures = (
  <SelectProceduresPanel transferDate="" selectedProcedureIds={NONE} onSelectionChange={vi.fn()} />
);
const groups = (
  <SelectFundGroupsPanel transferDate="" selectedGroupIds={NONE} onSelectionChange={vi.fn()} />
);

const PANELS = [
  {
    window: "a direct payment",
    panel: procedures,
    expand: "bank-transfer-procedure-expand",
    filter: "bank-transfer-procedure-filter",
    empty: "No procedures with status Created found.",
    noMatch: "No procedure matches “dupond”.",
  },
  {
    window: "a fund wire",
    panel: groups,
    expand: "bank-transfer-group-expand",
    filter: "bank-transfer-group-filter",
    empty: "No announced payment awaiting a wire.",
    noMatch: "No announced payment matches “dupond”.",
  },
];

const byId = (id: string) => document.getElementById(id) as HTMLElement;

describe("a broadened search that finds nothing (#1206)", () => {
  beforeEach(() => {
    useCacheStore.setState({ patients: [], funds: [] });
    vi.mocked(directGateway.getAllEligibleProceduresForDirectPayment).mockResolvedValue({
      success: true,
      data: [makeDirectPaymentCandidate()],
    });
    vi.mocked(gateway.getAllUnsettledFundGroups).mockResolvedValue({
      success: true,
      data: [makeFundGroupCandidate()],
    });
  });

  it.each(PANELS)("says that nothing matches, in the window of $window", async (row) => {
    render(row.panel);
    fireEvent.click(byId(row.expand));
    await screen.findByRole("checkbox");

    fireEvent.change(byId(row.filter), { target: { value: " dupond " } });

    expect(screen.getByText(row.noMatch)).toBeInTheDocument();
  });

  it.each(PANELS)(
    "says that nothing is to be paid with no text typed, in the window of $window",
    async (row) => {
      vi.mocked(directGateway.getAllEligibleProceduresForDirectPayment).mockResolvedValue({
        success: true,
        data: [],
      });
      vi.mocked(gateway.getAllUnsettledFundGroups).mockResolvedValue({ success: true, data: [] });
      render(row.panel);
      fireEvent.click(byId(row.expand));

      expect(await screen.findByText(row.empty)).toBeInTheDocument();
    },
  );
});
