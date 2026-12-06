import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { makeProcedure } from "@/tests/procedure.factory";
import { checkOverpayment } from "../gateway";
import { RecordOverpaymentModal } from "./RecordOverpaymentModal";

vi.mock("../gateway", () => ({
  checkOverpayment: vi.fn(),
  createOverpayment: vi.fn(),
  getSourceBankAccount: vi.fn(),
}));

describe("RecordOverpaymentModal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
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
});
