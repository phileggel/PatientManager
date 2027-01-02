import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SelectFundGroupsPanel } from "./SelectFundGroupsPanel";
import { SelectOpenProceduresPanel } from "./SelectOpenProceduresPanel";
import { SelectProceduresPanel } from "./SelectProceduresPanel";

const read = vi.fn();
vi.mock("../gateway", () => ({
  getOpenProceduresOfFund: () => read(),
  getUnsettledFundGroups: () => read(),
  getAllUnsettledFundGroups: () => read(),
}));
vi.mock("../direct_payment/gateway", () => ({
  getEligibleProceduresForDirectPayment: () => read(),
  getAllEligibleProceduresForDirectPayment: () => read(),
}));

const ON_CHANGE = vi.fn();
const NONE: string[] = [];

const openProcedures = (
  <SelectOpenProceduresPanel
    idPrefix="open"
    fundId="fund-1"
    selectedProcedureIds={NONE}
    onSelectionChange={ON_CHANGE}
  />
);
const groups = (
  <SelectFundGroupsPanel
    transferDate="2026-11-10"
    selectedGroupIds={NONE}
    onSelectionChange={ON_CHANGE}
  />
);
const procedures = (
  <SelectProceduresPanel
    transferDate="2026-11-10"
    selectedProcedureIds={NONE}
    onSelectionChange={ON_CHANGE}
  />
);

/** #869 — a list that could not be read does not say that it is empty. */
describe("the selection panels, their list not read", () => {
  beforeEach(() => {
    read.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });
  });

  it.each([
    ["open procedures", openProcedures, "open-load-error", "The procedures could not be loaded."],
    [
      "announced payments",
      groups,
      "bank-transfer-group-candidate-load-error",
      "The announced payments could not be loaded.",
    ],
    [
      "procedures of a direct payment",
      procedures,
      "bank-transfer-procedure-candidate-load-error",
      "The procedures could not be loaded.",
    ],
  ])("%s: the error stands in place of the empty message", async (_, panel, id, message) => {
    render(panel);

    const error = await screen.findByRole("alert");
    expect(error).toHaveTextContent(message);
    expect(error).toHaveAttribute("id", id);
    expect(screen.queryByText(/^No /)).toBeNull();
  });
});
