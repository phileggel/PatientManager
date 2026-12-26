import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { DirectPaymentProcedureCandidate } from "@/bindings";
import { SelectProceduresPanel } from "./SelectProceduresPanel";

const LONG_NAME = "DUPONT-DE-LA-FONTAINE Marie-Christine Alexandra";
const PROC: DirectPaymentProcedureCandidate = {
  procedure_id: "p-1",
  patient_id: "pat-1",
  procedure_date: "2026-11-02",
  billed_amount: 25000,
};

vi.mock("./useSelectProceduresPanel", () => ({
  useSelectProceduresPanel: () => ({
    loading: false,
    isExpanded: true,
    searchQuery: "",
    setSearchQuery: vi.fn(),
    filteredCandidates: [PROC],
    kept: [],
    getPatientName: () => LONG_NAME,
    toggleProcedure: vi.fn(),
    handleExpand: vi.fn(),
    needsDate: false,
  }),
}));

describe("SelectProceduresPanel", () => {
  it("#810 — a cut patient name is whole in its hover text, current and candidate rows alike", () => {
    render(
      <SelectProceduresPanel
        transferDate="2026-11-10"
        selectedProcedureIds={[]}
        onSelectionChange={vi.fn()}
        currentProcedures={[PROC]}
      />,
    );

    expect(screen.getAllByTitle(LONG_NAME)).toHaveLength(2);
  });

  it("#760 — the filter has a name, not a placeholder alone", () => {
    render(
      <SelectProceduresPanel
        transferDate="2026-11-10"
        selectedProcedureIds={[]}
        onSelectionChange={vi.fn()}
      />,
    );

    expect(screen.getByRole("textbox").getAttribute("aria-label")).toBe(
      "Search by patient, SSN or date…",
    );
  });
});
