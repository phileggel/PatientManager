import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Fund } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makeProcedure } from "@/tests/procedure.factory";
import { toastService } from "@/ui/components/snackbar";
import { createFundPayment, getCreatedProceduresByFund, getNewFundPaymentTotal } from "../gateway";
import { AddFundPaymentPanel } from "./AddFundPaymentPanel";

vi.mock("../gateway", () => ({
  createFundPayment: vi.fn(),
  getCreatedProceduresByFund: vi.fn(),
  getNewFundPaymentTotal: vi.fn(),
}));

const mockFunds: Fund[] = [
  {
    id: "f1",
    fund_identifier: "CPAM",
    name: "CPAM France",
    temp_id: null,
  },
  {
    id: "f2",
    fund_identifier: "MGEN",
    name: "MGEN Santé",
    temp_id: null,
  },
];

describe("AddFundPaymentPanel", () => {
  beforeEach(() => {
    // Setup store with mock funds
    useCacheStore.setState({ funds: mockFunds });
  });

  it("FPM-200: « Créer le paiement » is enabled on an empty form", () => {
    render(<AddFundPaymentPanel />);

    expect(screen.getByRole("button", { name: /Create Payment/i })).toBeEnabled();
  });

  it("FPM-200b: the procedures refusal takes the hint's place, tied to its button", async () => {
    vi.mocked(createFundPayment).mockResolvedValue({
      success: false,
      error: { code: "FundPaymentGroupInvalid", reasons: ["NothingSelected"] },
    });
    render(<AddFundPaymentPanel />);
    expect(screen.getByText("No procedures selected yet.")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: /Create Payment/i }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Please select at least one procedure",
    );
    expect(screen.queryByText("No procedures selected yet.")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Select procedures/i })).toHaveAccessibleDescription(
      "Please select at least one procedure",
    );
  });

  describe("FPM-520: the total of the procedures chosen", () => {
    async function choose() {
      const user = userEvent.setup();
      vi.mocked(getCreatedProceduresByFund).mockResolvedValue({
        success: true,
        data: [makeProcedure({ id: "p1", billed_amount: 50_000 })],
      });
      render(<AddFundPaymentPanel />);
      await user.selectOptions(screen.getByLabelText("Fund *"), "f1");
      await user.type(screen.getByLabelText("Payment Date *"), "2025-02-15");
      await user.click(screen.getByRole("button", { name: /Select procedures/i }));
      await user.click(await screen.findByRole("checkbox", { hidden: true }));
      await user.click(
        screen.getByRole("button", { name: /^Add Procedures \(1\)/i, hidden: true }),
      );
    }

    it("is the backend's", async () => {
      vi.mocked(getNewFundPaymentTotal).mockResolvedValue({ success: true, data: 49_990 });
      await choose();
      expect(await screen.findByText("€49.99")).toBeInTheDocument();
    });

    it("is a dash, with a message, when it cannot be known", async () => {
      vi.mocked(getNewFundPaymentTotal).mockResolvedValue({
        success: false,
        error: { code: "DatabaseError" },
      });
      await choose();
      expect(await screen.findByText("—")).toBeInTheDocument();
      expect(toastService.showSilently).toHaveBeenCalledWith(
        "error",
        expect.stringMatching(/database/i),
      );
    });
  });

  it("renders form with fund selector and date picker", () => {
    render(<AddFundPaymentPanel />);

    expect(screen.getByLabelText("Fund *")).toBeInTheDocument();
    expect(screen.getByLabelText("Payment Date *")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Select procedures/i })).toBeInTheDocument();
  });

  it("renders all funds in selector dropdown", () => {
    render(<AddFundPaymentPanel />);

    const fundSelect = screen.getByLabelText("Fund *") as HTMLSelectElement;
    expect(fundSelect.children).toHaveLength(3); // "Select a fund" + 2 funds
  });

  it("displays selected fund information when fund is chosen", async () => {
    const user = userEvent.setup();
    render(<AddFundPaymentPanel />);

    const fundSelect = screen.getByLabelText("Fund *");
    await user.selectOptions(fundSelect, "f2");

    await waitFor(() => {
      expect(screen.getByText("MGEN Santé")).toBeInTheDocument();
    });
  });

  it("hides fund display when no fund is selected", () => {
    render(<AddFundPaymentPanel />);

    expect(screen.queryByText("CPAM France")).not.toBeInTheDocument();
    expect(screen.queryByText("MGEN Santé")).not.toBeInTheDocument();
  });

  it("allows selecting fund and entering payment date", async () => {
    const user = userEvent.setup();
    render(<AddFundPaymentPanel />);

    const fundSelect = screen.getByLabelText("Fund *") as HTMLSelectElement;
    const dateInput = screen.getByLabelText("Payment Date *") as HTMLInputElement;

    await user.selectOptions(fundSelect, "f1");
    await user.type(dateInput, "2025-02-15");

    expect(fundSelect.value).toBe("f1");
    // The typed date reaches the form and is shown in the locale's format (#452)
    expect(dateInput.value).toBe("15/02/2025");
  });

  it("preserves fund selection when date is updated", async () => {
    const user = userEvent.setup();
    render(<AddFundPaymentPanel />);

    const fundSelect = screen.getByLabelText("Fund *");
    const dateInput = screen.getByLabelText("Payment Date *");

    await user.selectOptions(fundSelect, "f1");

    await waitFor(() => {
      expect(screen.getByText("CPAM France")).toBeInTheDocument();
    });

    await user.type(dateInput, "2025-02-15");

    // Fund info should still be displayed
    expect(screen.getByText("CPAM France")).toBeInTheDocument();
  });

  it("renders with empty fund list", () => {
    useCacheStore.setState({ funds: [] });
    render(<AddFundPaymentPanel />);

    const fundSelect = screen.getByLabelText("Fund *") as HTMLSelectElement;
    // Only "Select a fund" option
    expect(fundSelect.children).toHaveLength(1);
  });
});
