import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { makeBankEntry } from "@/tests/bank.factory";
import { toastService } from "@/ui/components/snackbar";

const deleteTransfer = vi.fn();

vi.mock("./useBankTransferOperations", () => ({
  useBankTransferOperations: () => ({ isLoading: false, error: null, deleteTransfer }),
}));
// The windows read the backend; their own tests cover them.
vi.mock("./add_bank_transfer_form/AddBankTransferModal", () => ({
  AddBankTransferModal: ({ isOpen }: { isOpen: boolean }) =>
    isOpen ? <div data-testid="add-window" /> : null,
}));
vi.mock("./edit_bank_transfer_modal/EditBankTransferModal", () => ({
  EditBankTransferModal: () => null,
}));
const getFundWires = vi.fn();
vi.mock("./gateway", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./gateway")>()),
  getFundWires: () => getFundWires(),
}));

import { BankEntryManager } from "./BankEntryManager";
import { useBankTransferStore } from "./store";

const check = makeBankEntry({
  id: "check",
  transfer_date: "2026-11-17",
  amount: 60000,
  transfer_type: "PATIENT_CHECK",
});

describe("BankEntryManager (#642)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useBankTransferStore.setState({ transfers: [check], loading: false, error: null });
  });

  it("opens the add window of a fund wire from its (+); a direct payment has none", async () => {
    getFundWires.mockResolvedValue({ success: true, data: [] });
    const { unmount } = render(<BankEntryManager kind="direct" />);
    expect(document.querySelector("[id^=fab-]")).toBeNull();
    unmount();

    render(<BankEntryManager kind="fund" />);
    await userEvent.click(document.getElementById("fab-create-fund-wire") as HTMLElement);

    expect(screen.getByTestId("add-window")).toBeInTheDocument();
  });

  it("deletes a payment once the deletion is confirmed (R5)", async () => {
    deleteTransfer.mockResolvedValue({ success: true, data: undefined });
    render(<BankEntryManager kind="direct" />);

    await userEvent.click(document.getElementById("direct-payment-delete-check") as HTMLElement);
    expect(deleteTransfer).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Delete" }));

    await waitFor(() => expect(deleteTransfer).toHaveBeenCalledWith("check"));
    expect(toastService.show).toHaveBeenCalledWith("success", "Payment deleted");
  });

  it("deletes nothing when the deletion is cancelled (R5)", async () => {
    render(<BankEntryManager kind="direct" />);

    await userEvent.click(document.getElementById("direct-payment-delete-check") as HTMLElement);
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(deleteTransfer).not.toHaveBeenCalled();
  });

  it("#733 (BSM-060): shows how many announced payments each wire settles, and only the wires settling none on demand", async () => {
    const settling = makeBankEntry({ id: "w-settling", transfer_date: "2026-11-24" });
    const orphan = makeBankEntry({ id: "w-orphan", transfer_date: "2026-11-18" });
    useBankTransferStore.setState({ transfers: [settling, orphan], loading: false, error: null });
    getFundWires.mockResolvedValue({
      success: true,
      data: [
        { wire: settling, settled_group_count: 2 },
        { wire: orphan, settled_group_count: 0 },
      ],
    });
    render(<BankEntryManager kind="fund" />);

    await waitFor(() =>
      expect(document.getElementById("fund-wire-settled-w-settling")).toHaveTextContent(
        "2 payments",
      ),
    );
    expect(document.getElementById("fund-wire-settled-w-orphan")).toHaveTextContent("No payment");

    await userEvent.selectOptions(
      document.getElementById("fund-wire-filter") as HTMLSelectElement,
      "none",
    );

    expect(document.getElementById("fund-wire-row-w-settling")).toBeNull();
    expect(document.getElementById("fund-wire-row-w-orphan")).not.toBeNull();
  });

  it("#733: says when the wires cannot be read, rather than listing none", async () => {
    getFundWires.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });
    render(<BankEntryManager kind="fund" />);

    await waitFor(() =>
      expect(toastService.showSilently).toHaveBeenCalledWith(
        "error",
        "An unexpected database error occurred",
      ),
    );
    // #869 — the list says so too, in place of its empty message.
    expect(screen.getByRole("alert")).toHaveTextContent("The fund wires could not be loaded.");
    expect(screen.queryByText(/^No fund wire/)).toBeNull();
  });

  it("#869: wires already listed stay when reading them again fails", async () => {
    const wire = makeBankEntry({ id: "w-1" });
    getFundWires.mockResolvedValueOnce({
      success: true,
      data: [{ wire, settled_group_count: 1 }],
    });
    getFundWires.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });
    render(<BankEntryManager kind="fund" />);
    await waitFor(() => expect(document.getElementById("fund-wire-row-w-1")).not.toBeNull());

    act(() => useBankTransferStore.setState({ transfers: [wire] }));

    await waitFor(() => expect(toastService.showSilently).toHaveBeenCalled());
    expect(document.getElementById("fund-wire-row-w-1")).not.toBeNull();
    expect(document.getElementById("fund-wire-load-error")).toBeNull();
  });

  it("#869: direct payments that cannot be read are not said to be none", () => {
    useBankTransferStore.setState({ transfers: [], error: { code: "DatabaseError" } });
    render(<BankEntryManager kind="direct" />);

    expect(screen.getByRole("alert")).toHaveTextContent("The direct payments could not be loaded.");
    expect(screen.queryByText(/^No direct payment/)).toBeNull();
  });

  it("#733: a filter that keeps no wire says that none matches", async () => {
    const settling = makeBankEntry({ id: "w-settling" });
    useBankTransferStore.setState({ transfers: [settling], loading: false, error: null });
    getFundWires.mockResolvedValue({
      success: true,
      data: [{ wire: settling, settled_group_count: 1 }],
    });
    render(<BankEntryManager kind="fund" />);
    await waitFor(() => expect(document.getElementById("fund-wire-row-w-settling")).not.toBeNull());

    await userEvent.selectOptions(
      document.getElementById("fund-wire-filter") as HTMLSelectElement,
      "none",
    );

    expect(screen.getByText("No wire matches.")).toBeInTheDocument();
  });
});
