// Regression guard for #60: SelectProcedureModal opens from inside the
// EditFundPaymentModal Dialog. Per ADR-008 it renders as a native <dialog>
// opened via showModal(), so the browser top layer stacks it above its
// parent by open order — no z-index tier involved. If a future edit demotes
// it to an inline overlay, the parent dialog could paint over it and its
// rows would be unselectable again.
import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "@/i18n/config";
import type { Procedure } from "@/bindings";
import { setTimeZone, TIME_ZONES } from "@/tests/timeZones";
import { ProcedureSelectionModal } from "./SelectProcedureModal";

const PRELOADED: Procedure[] = [
  {
    id: "proc-1",
    patient_id: "pat-1",
    fund_id: "fund-1",
    procedure_type_id: "type-1",
    procedure_date: "2026-05-15",
    billed_amount: 25000,
    payment_method: "NONE",
    fund_reconciliation_date: "",
    confirmed_payment_date: "",
    payment_status: "CREATED",
    written_off_on: null,
    expected_payment_method: "FUND",
    paid_amount: null,
  },
];

const defaultProps = {
  isOpen: true,
  fundId: "fund-1",
  initialSelectionIds: [],
  onConfirm: vi.fn(),
  onCancel: vi.fn(),
  preloadedProcedures: PRELOADED,
};

describe("ProcedureSelectionModal — stacking (#60)", () => {
  it("renders as a native <dialog> in the top layer, above any parent dialog", () => {
    render(<ProcedureSelectionModal {...defaultProps} />);
    const overlay = screen.getByRole("dialog");
    expect(overlay.tagName).toBe("DIALOG");
    expect((overlay as HTMLDialogElement).open).toBe(true);
    expect(overlay.className).not.toMatch(/z-\d/);
  });

  it("does not render when closed", () => {
    render(<ProcedureSelectionModal {...defaultProps} isOpen={false} />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});

describe.each(TIME_ZONES)("ProcedureSelectionModal in %s (#1146)", (zone) => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it("names the month of its procedures", () => {
    setTimeZone(zone);

    render(<ProcedureSelectionModal {...defaultProps} />);

    expect(screen.getByRole("option", { name: "May 2026" })).toBeInTheDocument();
  });
});
