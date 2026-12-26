import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { FundGroupCandidate } from "@/bindings";
import { SelectFundGroupsPanel } from "./SelectFundGroupsPanel";

const LONG_NAME = "Caisse primaire d'assurance maladie de la Sarthe — antenne 301";
const GROUP: FundGroupCandidate = {
  group_id: "g-1",
  fund_id: "f-1",
  payment_date: "2026-11-02",
  total_amount: 125000,
};

vi.mock("./useSelectFundGroupsPanel", () => ({
  useSelectFundGroupsPanel: () => ({
    loading: false,
    isExpanded: true,
    fundFilter: "",
    setFundFilter: vi.fn(),
    filteredCandidates: [GROUP],
    kept: [],
    getFundName: () => LONG_NAME,
    toggleGroup: vi.fn(),
    handleExpand: vi.fn(),
    needsDate: false,
  }),
}));

describe("SelectFundGroupsPanel", () => {
  it("#810 — a cut fund name is whole in its hover text, current and candidate rows alike", () => {
    render(
      <SelectFundGroupsPanel
        transferDate="2026-11-10"
        selectedGroupIds={[]}
        onSelectionChange={vi.fn()}
        currentGroups={[GROUP]}
      />,
    );

    expect(screen.getAllByTitle(LONG_NAME)).toHaveLength(2);
  });

  it("#760 — the filter has a name, not a placeholder alone", () => {
    render(
      <SelectFundGroupsPanel
        transferDate="2026-11-10"
        selectedGroupIds={[]}
        onSelectionChange={vi.fn()}
      />,
    );

    expect(screen.getByRole("textbox").getAttribute("aria-label")).toBe(
      "Filter by fund (name or identifier)…",
    );
  });
});
