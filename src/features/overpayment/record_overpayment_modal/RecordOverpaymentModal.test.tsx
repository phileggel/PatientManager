import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { makeProcedure } from "@/tests/procedure.factory";
import { checkOverpayment, getRefundSource } from "../gateway";
import { RecordOverpaymentModal } from "./RecordOverpaymentModal";

vi.mock("../gateway", () => ({
  checkOverpayment: vi.fn(),
  createOverpayment: vi.fn(),
  getRefundSource: vi.fn(),
}));

describe("RecordOverpaymentModal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(getRefundSource).mockResolvedValue({
      success: true,
      data: { refund_amount: 30_000, bank_account_id: null },
    });
    useCacheStore.setState({ bankAccounts: [] });
  });

  it("REF-045a: « Confirmer le remboursement » is enabled on an empty form, its refusals under the fields", async () => {
    vi.mocked(checkOverpayment).mockResolvedValue({
      success: false,
      error: { code: "OverpaymentInvalid", reasons: ["TransferTypeMissing", "BankAccountMissing"] },
    });
    render(
      <RecordOverpaymentModal
        isOpen
        sourceProcedure={makeProcedure({ id: "proc-1", confirmed_payment_date: "" })}
        patientLabel="Claire Moreau"
        onClose={vi.fn()}
        onSuccess={vi.fn()}
      />,
    );
    const confirm = screen.getByRole("button", { name: "Confirm Refund" });
    expect(confirm).toBeEnabled();

    await userEvent.click(confirm);

    expect(await screen.findByText("Payment method is required.")).toBeInTheDocument();
    expect(screen.getByText("Bank account is required.")).toBeInTheDocument();
  });

  it("REF-S7: both steps show the amount received, not the one billed", async () => {
    vi.mocked(checkOverpayment).mockResolvedValue({ success: true, data: null });
    render(
      <RecordOverpaymentModal
        isOpen
        sourceProcedure={makeProcedure({ billed_amount: 50_000, paid_amount: 30_000 })}
        patientLabel="Petit Emma"
        onClose={vi.fn()}
        onSuccess={vi.fn()}
      />,
    );
    const source = () => screen.getByLabelText("Source Procedure");
    await waitFor(() => expect(source()).toHaveDisplayValue(/30\.00/));

    await userEvent.click(screen.getByRole("button", { name: "Confirm Refund" }));

    await screen.findByText("Confirm Refund", { selector: "h2" });
    expect(source()).toHaveDisplayValue(/30\.00/);
  });

  it("REF-020: a refund is not confirmed while its amount is unknown", async () => {
    vi.mocked(getRefundSource).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });
    vi.mocked(checkOverpayment).mockResolvedValue({ success: true, data: null });
    render(
      <RecordOverpaymentModal
        isOpen
        sourceProcedure={makeProcedure()}
        patientLabel="Petit Emma"
        onClose={vi.fn()}
        onSuccess={vi.fn()}
      />,
    );

    await userEvent.click(screen.getByRole("button", { name: "Confirm Refund" }));

    await screen.findByText("Confirm Refund", { selector: "h2" });
    expect(screen.getByRole("button", { name: "Confirm Refund" })).toBeDisabled();
  });
});
