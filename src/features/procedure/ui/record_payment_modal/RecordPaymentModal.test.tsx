import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Procedure, ProcedureInvalidReason } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makePatient } from "@/tests/patient.factory";
import { makeActions, makeProcedure } from "@/tests/procedure.factory";
import { toastService } from "@/ui/components/snackbar";

vi.mock("../../api/gateway");
vi.mock("../../overpayment/gateway", () => ({
  getProcedureRefundByRefundProcedure: vi.fn(),
  getLinkedRefund: vi.fn(async () => ({ success: true, data: null })),
}));

import * as gateway from "../../api/gateway";
import { ProcedureFormModal } from "../procedure_form_modal/ProcedureFormModal";

const pay = vi.mocked(gateway.updateAndPayProcedure);

// The backend's answer to a form sent with no payment date: what else it lacks, then the date.
const lacks = (...others: ProcedureInvalidReason[]) => {
  pay.mockResolvedValueOnce({
    success: false,
    error: { code: "ProcedureInvalid", reasons: [...others, "PaymentDateEmpty"] },
  });
};

beforeEach(() => {
  vi.clearAllMocks();
  pay.mockResolvedValue({ success: true, data: true });
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 20, 10) });
  useCacheStore.setState({
    patients: [{ ...makePatient({ id: "alice" }), name: "Alice" }],
    funds: [],
    procedureTypes: [
      { id: "procedure-type-1", name: "Consultation", default_amount: 45000, category: null },
    ],
  });
});

afterEach(() => {
  vi.useRealTimers();
});

const byId = (id: string) => document.getElementById(id) as HTMLInputElement;
const recordButton = () => screen.queryByRole("button", { name: "Record payment" });
const dateWindow = () => screen.findByRole("dialog", { name: "Record payment" });
const type = (id: string, value: string) => fireEvent.change(byId(id), { target: { value } });

function openProcedure(overrides?: Partial<Procedure>) {
  const procedure = makeProcedure({
    patient_id: "alice",
    fund_id: null,
    procedure_date: "2026-12-14",
    billed_amount: 45000,
    expected_payment_method: "CHECK",
    ...overrides,
  });
  const onClose = vi.fn();
  const onSuccess = vi.fn();
  render(
    <ProcedureFormModal
      mode="edit"
      procedure={procedure}
      actions={makeActions()}
      isOpen
      onClose={onClose}
      onSuccess={onSuccess}
    />,
  );
  return { onClose, onSuccess };
}

describe("a payment recorded from the window of its procedure", () => {
  it("prc_s13_prc_026 the amount typed is paid, dated today", async () => {
    const { onClose, onSuccess } = openProcedure();
    type("procedure-form-amount", "50");
    lacks();
    await userEvent.click(recordButton() as HTMLElement);

    const asked = await dateWindow();
    expect(asked).toHaveTextContent(/Check of .*50\.00.* from Alice, for the procedure of 14\/12/);
    expect(byId("procedure-payment-date")).toHaveValue("20/12/2026");
    await userEvent.click(within(asked).getByRole("button", { name: "Save" }));

    await waitFor(() => expect(onClose).toHaveBeenCalledOnce());
    expect(onSuccess).toHaveBeenCalledOnce();
    expect(pay).toHaveBeenLastCalledWith(
      expect.objectContaining({ billed_amount: 50000, expected_payment_method: "CHECK" }),
      "2026-12-20",
    );
    expect(toastService.show).toHaveBeenCalledWith("success", "Payment recorded");
  });

  it("prc_s14_prc_018 a cancel goes back to what was typed, nothing saved", async () => {
    const { onClose } = openProcedure();
    type("procedure-form-amount", "50");
    lacks();
    await userEvent.click(recordButton() as HTMLElement);
    await userEvent.click(within(await dateWindow()).getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("dialog", { name: "Record payment" })).not.toBeInTheDocument();
    expect(byId("procedure-form-amount").value).toMatch(/^50/);
    expect(onClose).not.toHaveBeenCalled();

    await userEvent.click(byId("procedure-form-modal-close"));
    expect(onClose).toHaveBeenCalledOnce();
    expect(pay).toHaveBeenCalledExactlyOnceWith(expect.anything(), "");
    expect(gateway.updateProcedure).not.toHaveBeenCalled();
  });

  it("prc_s15_prc_038 a card chosen in place of the fund is paid", async () => {
    const { onClose } = openProcedure({ expected_payment_method: "FUND" });
    expect(recordButton()).not.toBeInTheDocument();
    await userEvent.click(byId("procedure-form-payment-method-BANK_CARD"));
    expect(recordButton()).toBeInTheDocument();
    lacks();
    await userEvent.click(recordButton() as HTMLElement);
    const asked = await dateWindow();
    expect(asked).toHaveTextContent(/^.*Card payment of .*45\.00.* from Alice/);
    await userEvent.click(within(asked).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onClose).toHaveBeenCalledOnce());
    expect(pay).toHaveBeenLastCalledWith(
      expect.objectContaining({ expected_payment_method: "BANK_CARD" }),
      "2026-12-20",
    );
  });

  it("prc_038 nothing billed, no payment is offered", () => {
    openProcedure();
    type("procedure-form-amount", "0");
    expect(recordButton()).not.toBeInTheDocument();
  });

  it("prc_s16_prc_039 what the procedure lacks is said in its window, and no date is asked", async () => {
    openProcedure();
    lacks("ProcedureDateEmpty");
    await userEvent.click(recordButton() as HTMLElement);

    expect(await screen.findByRole("alert")).toHaveTextContent("Enter the procedure date.");
    expect(screen.queryByRole("dialog", { name: "Record payment" })).not.toBeInTheDocument();
  });

  it("prc_039 a refused payment date is said under it, the window left open", async () => {
    openProcedure();
    lacks();
    await userEvent.click(recordButton() as HTMLElement);
    const asked = await dateWindow();
    type("procedure-payment-date", "");
    lacks();
    await userEvent.click(within(asked).getByRole("button", { name: "Save" }));

    expect(await within(asked).findByRole("alert")).toHaveTextContent("Enter the payment date.");
  });

  it("prc_039 any other refusal leaves the window open, its date kept", async () => {
    const { onClose } = openProcedure();
    lacks();
    await userEvent.click(recordButton() as HTMLElement);
    const asked = await dateWindow();
    type("procedure-payment-date", "18/12/2026");
    pay.mockResolvedValueOnce({
      success: false,
      error: { code: "ProcedureStatusNotCreated", procedure_id: "procedure-1" },
    });
    await userEvent.click(within(asked).getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(toastService.show).toHaveBeenCalledWith("error", "This procedure is already paid."),
    );
    expect(byId("procedure-payment-date")).toHaveValue("18/12/2026");
    expect(onClose).not.toHaveBeenCalled();
  });

  it("is not closed while the payment is being saved", async () => {
    openProcedure();
    lacks();
    await userEvent.click(recordButton() as HTMLElement);
    const asked = await dateWindow();
    pay.mockReturnValueOnce(new Promise(() => {}));
    await userEvent.click(within(asked).getByRole("button", { name: "Save" }));
    // What the browser sends on Escape.
    fireEvent(asked, new Event("cancel", { cancelable: true }));

    expect(asked).toBeInTheDocument();
    expect(within(asked).getByRole("button", { name: "Close" })).toBeDisabled();
  });
});
