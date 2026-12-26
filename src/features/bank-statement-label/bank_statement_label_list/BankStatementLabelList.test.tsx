import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import * as gateway from "../gateway";
import { BankStatementLabelList } from "./BankStatementLabelList";
import { useBankStatementLabelList } from "./useBankStatementLabelList";

vi.mock("../gateway");

const list = (state: { loading: boolean; loadFailed: boolean }) => (
  <BankStatementLabelList searchTerm="" rows={[]} reassign={vi.fn()} remove={vi.fn()} {...state} />
);

it("offers the report on a failed load only (#349)", () => {
  const { rerender } = render(list({ loading: false, loadFailed: false }));
  expect(screen.queryByRole("button", { name: "Report" })).toBeNull();

  rerender(list({ loading: false, loadFailed: true }));
  expect(screen.getByRole("alert")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Report" })).toBeInTheDocument();
});

const Page = () => <BankStatementLabelList searchTerm="" {...useBankStatementLabelList()} />;

it.each([
  { change: "reassignment", open: "Edit label VIR CPAM", confirm: "Save" },
  { change: "deletion", open: "Delete label VIR CPAM", confirm: "Delete" },
])(
  "BAS-042, BAS-043: a $change that throws leaves the window usable",
  async ({ open, confirm }) => {
    vi.mocked(gateway.listBankStatementLabels).mockResolvedValue({
      success: true,
      data: [{ id: "m1", bank_account_id: "acc-1", bank_label: "VIR CPAM", fund_id: null }],
    });
    vi.mocked(gateway.reassignBankStatementLabel).mockRejectedValue(new Error("the call is lost"));
    vi.mocked(gateway.deleteBankStatementLabel).mockRejectedValue(new Error("the call is lost"));
    const user = userEvent.setup();
    render(<Page />);

    await user.click(await screen.findByRole("button", { name: open }));
    await user.click(screen.getByRole("button", { name: confirm }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    await user.click(screen.getByRole("button", { name: open }));
    expect(screen.getByRole("button", { name: confirm })).toBeEnabled();
  },
);
