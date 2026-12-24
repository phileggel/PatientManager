import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import "@/i18n/config";
import * as gateway from "../gateway";
import { CancelRefundDialog } from "./CancelRefundDialog";

vi.mock("../gateway", () => ({ cancelOverpayment: vi.fn() }));

it("REF-210: both buttons wait for the cancellation asked for", async () => {
  let answer: (result: { success: true; data: null }) => void = () => {};
  vi.mocked(gateway.cancelOverpayment).mockReturnValue(
    new Promise((resolve) => {
      answer = resolve;
    }),
  );
  const onClose = vi.fn();
  render(
    <CancelRefundDialog
      isOpen
      sourceProcedureId="source-1"
      linkedRefund={null}
      onClose={onClose}
      onSuccess={vi.fn()}
    />,
  );
  const button = (name: string) => document.getElementById(`cancel-refund-dialog-${name}`);

  await userEvent.click(screen.getByRole("button", { name: "Cancel Refund" }));

  expect(button("confirm")).toBeDisabled();
  expect(button("cancel")).toBeDisabled();
  expect(onClose).not.toHaveBeenCalled();

  answer({ success: true, data: null });
  await waitFor(() => expect(onClose).toHaveBeenCalled());
  expect(gateway.cancelOverpayment).toHaveBeenCalledTimes(1);
});
