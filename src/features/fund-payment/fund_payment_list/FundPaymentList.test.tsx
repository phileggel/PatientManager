import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { formatCurrency } from "@/ui/format/formatters";
import { FundPaymentList } from "./FundPaymentList";

vi.mock("./useFundPaymentList", () => ({
  useFundPaymentList: vi.fn(),
}));

vi.mock("../edit_fund_payment_modal/EditFundPaymentModal", () => ({
  // Names the group it is opened on, and whether it is read-only.
  EditFundPaymentModal: ({
    isOpen,
    payment,
    isReadOnly,
  }: {
    isOpen: boolean;
    payment: { id: string } | null;
    isReadOnly: boolean;
  }) =>
    isOpen ? (
      <output>{`editing ${payment?.id} ${isReadOnly ? "read-only" : "editable"}`}</output>
    ) : null,
}));

import { makeFundPaymentGroup } from "@/tests/fund-payment.factory";
import { useFundPaymentList } from "./useFundPaymentList";

const makeGroup = (id: string, isLocked: boolean) =>
  makeFundPaymentGroup({ id, payment_date: "2026-03-01", is_locked: isLocked });

const makeRow = (
  id: string,
  isLocked: boolean,
  range?: { startDate: string | undefined; endDate: string | undefined },
) => ({
  rowId: `row-${id}`,
  id,
  fundId: "fund-1",
  fundName: "CPAM - Test",
  paymentDate: "2026-03-01",
  procedureStartDate: range?.startDate,
  procedureEndDate: range?.endDate,
  totalAmount: 150000,
  procedureCount: 1,
  isLocked,
  receipt: isLocked ? ("received" as const) : ("pending" as const),
});

describe("FundPaymentList", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("renders rows in loading state", () => {
    vi.mocked(useFundPaymentList).mockReturnValue({
      fundPaymentRows: [],
      groups: [],
      loading: true,
      deleteGroup: vi.fn(),
    });

    render(<FundPaymentList />);

    expect(screen.getByText(/loading/i)).toBeInTheDocument();
  });

  it("renders fund payment rows", () => {
    vi.mocked(useFundPaymentList).mockReturnValue({
      fundPaymentRows: [makeRow("g1", false)],
      groups: [makeGroup("g1", false)],
      loading: false,
      deleteGroup: vi.fn(),
    });

    render(<FundPaymentList />);

    expect(screen.getByText("CPAM - Test")).toBeInTheDocument();
  });

  it("renders totalAmount with locale-aware currency, never raw thousandths or bare numbers", () => {
    vi.mocked(useFundPaymentList).mockReturnValue({
      fundPaymentRows: [makeRow("g1", false)],
      groups: [makeGroup("g1", false)],
      loading: false,
      deleteGroup: vi.fn(),
    });

    render(<FundPaymentList />);

    // Test setup pins i18n locale to en-GB → `€150.00`. Comparing to the
    // helper's own output keeps the assertion locale-aware.
    expect(screen.getByText(formatCurrency(150000, "en-GB"))).toBeInTheDocument();
    // No raw thousandths leak
    expect(screen.queryByText("150000")).not.toBeInTheDocument();
  });

  describe("R18 — locked group visual feedback", () => {
    beforeEach(() => {
      vi.mocked(useFundPaymentList).mockReturnValue({
        fundPaymentRows: [makeRow("g1", true)],
        groups: [makeGroup("g1", true)],
        loading: false,
        deleteGroup: vi.fn(),
      });
    });

    it("shows lock icon for locked group", () => {
      render(<FundPaymentList />);
      // Lock icon renders as an SVG inside the fund name cell
      const fundNameCell = screen.getByText("CPAM - Test").closest("td");
      expect(fundNameCell?.querySelector("svg")).toBeInTheDocument();
    });

    it("shows an enabled view button for a locked group", () => {
      render(<FundPaymentList />);
      const viewButton = screen.getByRole("button", { name: /view payment for CPAM - Test/i });
      expect(viewButton).not.toBeDisabled();
    });

    it("disables the delete button for a locked group", () => {
      render(<FundPaymentList />);
      const deleteButton = screen.getByRole("button", { name: /delete payment for CPAM - Test/i });
      expect(deleteButton).toBeDisabled();
    });
  });

  describe("FPM-360 — care-period range in date cell", () => {
    it("renders 'start → end' when range spans multiple dates", () => {
      vi.mocked(useFundPaymentList).mockReturnValue({
        fundPaymentRows: [makeRow("g1", false, { startDate: "2026-01-15", endDate: "2026-02-28" })],
        groups: [makeGroup("g1", false)],
        loading: false,
        deleteGroup: vi.fn(),
      });

      render(<FundPaymentList />);

      // Test setup pins i18n locale to en-GB → DD/MM/YYYY format.
      expect(screen.getByText(/15\/01\/2026.*→.*28\/02\/2026/)).toBeInTheDocument();
    });

    it("renders a single date when start equals end", () => {
      vi.mocked(useFundPaymentList).mockReturnValue({
        fundPaymentRows: [makeRow("g1", false, { startDate: "2026-01-15", endDate: "2026-01-15" })],
        groups: [makeGroup("g1", false)],
        loading: false,
        deleteGroup: vi.fn(),
      });

      render(<FundPaymentList />);

      expect(screen.getByText("15/01/2026")).toBeInTheDocument();
      // No arrow when collapsed to a single date
      expect(screen.queryByText(/→/)).not.toBeInTheDocument();
    });

    it("renders a dash when no procedure dates resolved", () => {
      vi.mocked(useFundPaymentList).mockReturnValue({
        fundPaymentRows: [makeRow("g1", false, { startDate: undefined, endDate: undefined })],
        groups: [makeGroup("g1", false)],
        loading: false,
        deleteGroup: vi.fn(),
      });

      render(<FundPaymentList />);

      expect(screen.getByText("—")).toBeInTheDocument();
    });
  });

  describe("unlocked group buttons", () => {
    beforeEach(() => {
      vi.mocked(useFundPaymentList).mockReturnValue({
        fundPaymentRows: [makeRow("g1", false)],
        groups: [makeGroup("g1", false)],
        loading: false,
        deleteGroup: vi.fn(),
      });
    });

    it("enables the edit button for an unlocked group", () => {
      render(<FundPaymentList />);
      const editButton = screen.getByRole("button", { name: /edit payment for CPAM - Test/i });
      expect(editButton).not.toBeDisabled();
    });

    it("enables the delete button for an unlocked group", () => {
      render(<FundPaymentList />);
      const deleteButton = screen.getByRole("button", {
        name: /delete payment for CPAM - Test/i,
      });
      expect(deleteButton).not.toBeDisabled();
    });
  });

  describe("FPM-530: a double-click on a row", () => {
    const rows = (locked: boolean) =>
      vi.mocked(useFundPaymentList).mockReturnValue({
        fundPaymentRows: [makeRow("g1", locked)],
        groups: [makeGroup("g1", locked)],
        loading: false,
        deleteGroup: vi.fn(),
      });

    it("opens the edit of its group", async () => {
      const user = userEvent.setup();
      rows(false);
      render(<FundPaymentList />);

      await user.dblClick(screen.getByText("CPAM - Test"));

      expect(screen.getByRole("status").textContent).toBe("editing g1 editable");
    });

    it("opens a locked group read-only", async () => {
      const user = userEvent.setup();
      rows(true);
      render(<FundPaymentList />);

      await user.dblClick(screen.getByText("CPAM - Test"));

      expect(screen.getByRole("status").textContent).toBe("editing g1 read-only");
    });

    it("does not open on a single click", async () => {
      const user = userEvent.setup();
      rows(false);
      render(<FundPaymentList />);

      await user.click(screen.getByText("CPAM - Test"));

      expect(screen.queryByRole("status")).toBeNull();
    });
  });

  describe("delete confirmation flow", () => {
    function renderWithDelete(deleteGroup: (id: string, fundName: string) => Promise<boolean>) {
      vi.mocked(useFundPaymentList).mockReturnValue({
        fundPaymentRows: [makeRow("g1", false)],
        groups: [makeGroup("g1", false)],
        loading: false,
        deleteGroup,
      });
      render(<FundPaymentList />);
    }

    it("confirm calls deleteGroup with id + fund name and closes the dialog on success", async () => {
      const user = userEvent.setup();
      const deleteGroup = vi.fn().mockResolvedValue(true);
      renderWithDelete(deleteGroup);

      await user.click(screen.getByRole("button", { name: /delete payment for CPAM - Test/i }));
      expect(screen.getByRole("dialog", { name: "Delete Announced Payment?" })).toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Delete" }));

      expect(deleteGroup).toHaveBeenCalledWith("g1", "CPAM - Test");
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      });
    });

    // #831 — a failed delete keeps the dialog open for a retry.
    it("keeps the dialog open when deleteGroup reports failure, so the user can retry", async () => {
      const user = userEvent.setup();
      const deleteGroup = vi.fn().mockResolvedValue(false);
      renderWithDelete(deleteGroup);

      await user.click(screen.getByRole("button", { name: /delete payment for CPAM - Test/i }));
      await user.click(screen.getByRole("button", { name: "Delete" }));

      expect(deleteGroup).toHaveBeenCalledWith("g1", "CPAM - Test");
      expect(screen.getByRole("dialog", { name: "Delete Announced Payment?" })).toBeInTheDocument();
    });

    it("#831: a second confirm while the delete runs sends nothing more", async () => {
      const user = userEvent.setup();
      let finish: (deleted: boolean) => void = () => {};
      const deleteGroup = vi.fn().mockReturnValue(new Promise<boolean>((r) => (finish = r)));
      renderWithDelete(deleteGroup);

      await user.click(screen.getByRole("button", { name: /delete payment for CPAM - Test/i }));
      await user.click(screen.getByRole("button", { name: "Delete" }));
      await user.click(screen.getByRole("button", { name: "Delete" }));
      finish(false);

      expect(deleteGroup).toHaveBeenCalledTimes(1);
    });

    it("cancel closes the dialog without calling deleteGroup", async () => {
      const user = userEvent.setup();
      const deleteGroup = vi.fn().mockResolvedValue(true);
      renderWithDelete(deleteGroup);

      await user.click(screen.getByRole("button", { name: /delete payment for CPAM - Test/i }));
      await user.click(screen.getByRole("button", { name: "Cancel" }));

      expect(deleteGroup).not.toHaveBeenCalled();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });

  it("#733: tags each payment received or not yet received, and keeps only the pending ones on demand", async () => {
    vi.mocked(useFundPaymentList).mockReturnValue({
      fundPaymentRows: [makeRow("g1", true), makeRow("g2", false)],
      groups: [makeGroup("g1", true), makeGroup("g2", false)],
      loading: false,
      deleteGroup: vi.fn(),
    });
    render(<FundPaymentList />);

    expect(document.getElementById("fund-payment-receipt-g1")).toHaveTextContent("Received");
    expect(document.getElementById("fund-payment-receipt-g2")).toHaveTextContent(
      "Not yet received",
    );

    await userEvent.selectOptions(
      document.getElementById("fund-payment-receipt-filter") as HTMLSelectElement,
      "pending",
    );

    expect(document.getElementById("fund-payment-receipt-g1")).toBeNull();
    expect(document.getElementById("fund-payment-receipt-g2")).not.toBeNull();
    expect(screen.getByText("Announced Fund Payments (1)")).toBeInTheDocument();
  });
});
