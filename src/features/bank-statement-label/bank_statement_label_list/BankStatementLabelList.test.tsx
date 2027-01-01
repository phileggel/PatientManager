import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { SnackbarLayer, useSnackbar } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import { BankStatementLabelList } from "./BankStatementLabelList";
import { useBankStatementLabelList } from "./useBankStatementLabelList";

vi.mock("../gateway");
// The real service: the test setup replaces it everywhere else.
vi.unmock("@/ui/components/snackbar/toastService");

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

function PageWithMessages() {
  const { snackbars, dismissSnackbar } = useSnackbar();
  return (
    <>
      <Page />
      <SnackbarLayer snackbars={snackbars} onDismiss={dismissSnackbar} />
    </>
  );
}

it.each([
  { change: "reassignment", open: "Edit label VIR CPAM", confirm: "Save" },
  { change: "deletion", open: "Delete label VIR CPAM", confirm: "Delete" },
])(
  "says that the label of a refused $change is gone, its window closed (#1273)",
  async ({ open, confirm }) => {
    vi.mocked(gateway.listBankStatementLabels)
      .mockResolvedValueOnce({
        success: true,
        data: [{ id: "m1", bank_account_id: "acc-1", bank_label: "VIR CPAM", fund_id: null }],
      })
      .mockImplementation(async () => {
        await new Promise((done) => setTimeout(done, 20));
        return { success: true, data: [] };
      });
    const gone = { success: false, error: { code: "LabelMappingNotFound" } } as const;
    vi.mocked(gateway.reassignBankStatementLabel).mockResolvedValue(gone);
    vi.mocked(gateway.deleteBankStatementLabel).mockResolvedValue(gone);
    const user = userEvent.setup();
    render(<PageWithMessages />);

    await user.click(await screen.findByRole("button", { name: open }));
    await user.click(screen.getByRole("button", { name: confirm }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(document.querySelector('[id^="snackbar-"]')).toBeInTheDocument());
  },
);

it("is sorted from the keyboard, and says so (#1213)", async () => {
  const label = (id: string, bank_label: string) => ({
    id,
    bank_account_id: "acc-1",
    bank_label,
    fund_id: null,
  });
  vi.mocked(gateway.listBankStatementLabels).mockResolvedValue({
    success: true,
    data: [label("m1", "VIR CPAM"), label("m2", "VIR MGEN")],
  });
  const user = userEvent.setup();
  render(<Page />);
  await screen.findByText("VIR CPAM");
  const shown = () => screen.getAllByText(/^VIR /).map((cell) => cell.textContent);

  await user.tab();
  await user.tab();
  await user.keyboard("{Enter}");
  expect(screen.getByRole("columnheader", { name: "Label" })).toHaveAttribute(
    "aria-sort",
    "ascending",
  );
  expect(shown()).toEqual(["VIR CPAM", "VIR MGEN"]);

  await user.keyboard("{Enter}");
  expect(shown()).toEqual(["VIR MGEN", "VIR CPAM"]);
});
