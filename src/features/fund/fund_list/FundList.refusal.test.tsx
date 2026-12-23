import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { SnackbarLayer, useSnackbar } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import { FundList } from "./FundList";

// The real messages: the test setup replaces them everywhere else.
vi.unmock("@/ui/components/snackbar/toastService");
vi.mock("../gateway");

function Page() {
  const { snackbars, dismissSnackbar } = useSnackbar();
  return (
    <>
      <FundList searchTerm="" />
      <SnackbarLayer snackbars={snackbars} onDismiss={dismissSnackbar} />
    </>
  );
}

it("DGR-S4 — a refused deletion offers the report", async () => {
  useCacheStore.setState({
    funds: [{ id: "f1", fund_identifier: "931", name: "Caisse Exemple", temp_id: null }],
  });
  vi.mocked(gateway.deleteFund).mockResolvedValue({
    success: false,
    error: { code: "FundInUse", procedure_count: 2, payment_group_count: 0 },
  });
  render(<Page />);
  await userEvent.click(document.getElementById("fund-delete-f1") as HTMLElement);
  await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Delete" }));

  const message = await screen.findByText(/Failed to delete fund/);
  expect(message).not.toHaveTextContent("Error:");
  expect(screen.getByRole("button", { name: "Report" })).toBeInTheDocument();
});
