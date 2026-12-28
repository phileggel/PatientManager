import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { LinkedRefund, Procedure, RefundSourceCandidate } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makePatient } from "@/tests/patient.factory";
import { makeActions, makeProcedure } from "@/tests/procedure.factory";
import { toastService } from "@/ui/components/snackbar";
import { ProcedureFormModal } from "../../ui/procedure_form_modal/ProcedureFormModal";
import * as gateway from "../gateway";

vi.mock("../gateway", () => ({
  getLinkedRefund: vi.fn(),
  getRefundSources: vi.fn(),
  linkRefund: vi.fn(),
  cancelOverpayment: vi.fn(),
  getProcedureRefundByRefundProcedure: vi.fn(),
}));

const CLAIRE = makePatient({ id: "claire" }); // name: "Marie Dupont"

const LINE = makeProcedure({
  id: "line",
  patient_id: "claire",
  procedure_date: "2026-09-14",
  billed_amount: -76800,
  payment_status: "RECONCILED",
});

const EXACT: RefundSourceCandidate = {
  procedure_id: "exact",
  patient_name: "Marie Dupont",
  ssn: "2000000000001",
  procedure_date: "2026-09-14",
  received_amount: 76800,
  payment_status: "FUND_PAID",
  gap: 0,
};

const NEARBY: RefundSourceCandidate = {
  ...EXACT,
  procedure_id: "nearby",
  procedure_date: "2026-09-02",
  received_amount: 80000,
  gap: 3200,
};

const LINKED: LinkedRefund = {
  source_procedure_id: "source",
  source_patient_id: "claire",
  source_procedure_date: "2026-09-14",
  source_received_amount: 76800,
  source_status_once_cancelled: "FUND_PAID",
  refund_amount: -76800,
  payment_date: "2026-11-20",
};

const onClose = vi.fn();
const onSuccess = vi.fn();

function renderWindow(mode: "view" | "overpaid" | "refund", procedure: Procedure) {
  return render(
    <ProcedureFormModal
      mode={mode}
      procedure={procedure}
      actions={makeActions({ can_edit: false, can_link: true })}
      isOpen
      onClose={onClose}
      onSuccess={onSuccess}
    />,
  );
}

async function openTheLink() {
  renderWindow("view", LINE);
  await userEvent.click(screen.getByRole("button", { name: "Link to a procedure" }));
  return within(await screen.findByRole("dialog", { name: "Link to the overpaid procedure" }));
}

beforeEach(() => {
  vi.clearAllMocks();
  useCacheStore.setState({ patients: [CLAIRE], funds: [], procedureTypes: [], bankAccounts: [] });
  vi.mocked(gateway.getLinkedRefund).mockResolvedValue({ success: true, data: LINKED });
  vi.mocked(gateway.getRefundSources).mockResolvedValue({
    success: true,
    data: { exact: [EXACT], nearby: [NEARBY] },
  });
  vi.mocked(gateway.linkRefund).mockResolvedValue({ success: true, data: null });
  vi.mocked(gateway.cancelOverpayment).mockResolvedValue({ success: true, data: null });
});

describe("a negative line is linked from its window (REF-S1)", () => {
  it("offers the link, not the refund", () => {
    renderWindow("view", { ...LINE, payment_status: "FUND_PAID" });

    expect(screen.getByRole("button", { name: "Link to a procedure" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Refund" })).not.toBeInTheDocument();
  });

  it("lists the exact sources, then the nearby ones with their gap, and links the one picked", async () => {
    const dialog = await openTheLink();

    const [exact, nearby] = await dialog.findAllByRole("listitem");
    expect(exact).toHaveTextContent("14/09/2026 · received €76.80 · Paid");
    expect(exact).not.toHaveTextContent("than the line");
    expect(nearby).toHaveTextContent("€3.20 more than the line");

    await userEvent.click(
      within(exact as HTMLElement).getByRole("button", { name: "Link this procedure" }),
    );

    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(gateway.linkRefund).toHaveBeenCalledWith({
      source_procedure_id: "exact",
      refund_procedure_id: "line",
    });
    expect(onSuccess).toHaveBeenCalled();
    expect(toastService.show).toHaveBeenCalledWith("success", expect.stringContaining("linked"));
  });

  it("says when no procedure matches", async () => {
    vi.mocked(gateway.getRefundSources).mockResolvedValue({
      success: true,
      data: { exact: [], nearby: [] },
    });

    const dialog = await openTheLink();

    expect(await dialog.findByText("No paid procedure matches this line.")).toBeInTheDocument();
  });

  it.each([
    [
      "refused",
      () =>
        vi
          .mocked(gateway.getRefundSources)
          .mockResolvedValue({ success: false, error: { code: "DatabaseError" } }),
    ],
    ["broken", () => vi.mocked(gateway.getRefundSources).mockRejectedValue(new Error("down"))],
  ])("a %s read says so, never that nothing matches", async (_, fail) => {
    fail();

    const dialog = await openTheLink();

    expect(await dialog.findByRole("alert")).toHaveTextContent("could not be read");
    expect(dialog.queryByText("No paid procedure matches this line.")).not.toBeInTheDocument();
  });

  it.each([
    [
      "refused (REF-254)",
      () =>
        vi
          .mocked(gateway.linkRefund)
          .mockResolvedValue({ success: false, error: { code: "SourceNotRefundable" } }),
      "This procedure is not eligible for a refund.",
    ],
    [
      "broken",
      () => vi.mocked(gateway.linkRefund).mockRejectedValue(new Error("network down")),
      "An unexpected error occurred.",
    ],
  ])("a %s link keeps the window open and says why", async (_, fail, message) => {
    fail();
    const dialog = await openTheLink();

    const [first] = await dialog.findAllByRole("button", { name: "Link this procedure" });
    await userEvent.click(first as HTMLElement);

    await waitFor(() => expect(toastService.show).toHaveBeenCalledWith("error", message));
    expect(onClose).not.toHaveBeenCalled();
    expect(dialog.getAllByRole("listitem")).toHaveLength(2);
  });
});

describe("a link is cancelled from either side (REF-S2)", () => {
  it.each([
    [
      "overpaid",
      "Taken back by the fund",
      "Fund payment of 20/11/2026 — -€76.80",
      makeProcedure({ id: "source", patient_id: "claire", payment_status: "OVERPAID" }),
    ],
    [
      "refund",
      "Overpaid procedure",
      "Marie Dupont — €76.80 (14/09/2026)",
      { ...LINE, payment_status: "OVERPAYMENT_REFUND" },
    ],
  ] as const)(
    "%s window: shows the other side and cancels the link",
    async (mode, label, value, procedure) => {
      renderWindow(mode, procedure);

      expect(await screen.findByLabelText(label)).toHaveValue(value);
      await userEvent.click(screen.getByRole("button", { name: "Cancel the link" }));
      const dialog = within(await screen.findByRole("dialog", { name: "Cancel the link" }));
      expect(
        dialog.getByText(/procedure of 14\/09\/2026 gets its status “Paid” back/),
      ).toBeInTheDocument();
      await userEvent.click(dialog.getByRole("button", { name: "Cancel the link" }));

      await waitFor(() => expect(onClose).toHaveBeenCalled());
      expect(gateway.cancelOverpayment).toHaveBeenCalledWith({ source_procedure_id: "source" });
      expect(gateway.getProcedureRefundByRefundProcedure).not.toHaveBeenCalled();
      expect(toastService.show).toHaveBeenCalledWith("success", "Link cancelled.");
    },
  );

  it("another refund keeps its own words", async () => {
    vi.mocked(gateway.getLinkedRefund).mockResolvedValue({ success: true, data: null });
    renderWindow("overpaid", makeProcedure({ id: "source", payment_status: "OVERPAID" }));

    const button = screen.getByRole("button", { name: "Cancel Refund" });
    await waitFor(() => expect(button).toBeEnabled());
    await userEvent.click(button);

    expect(await screen.findByRole("dialog", { name: "Cancel Refund" })).toBeInTheDocument();
    expect(screen.queryByLabelText("Taken back by the fund")).not.toBeInTheDocument();
  });

  it.each([
    [
      "refused",
      () =>
        vi
          .mocked(gateway.getLinkedRefund)
          .mockResolvedValue({ success: false, error: { code: "DatabaseError" } }),
    ],
    ["broken", () => vi.mocked(gateway.getLinkedRefund).mockRejectedValue(new Error("down"))],
  ])("a %s read says so, and a click reads again before any cancellation", async (_, fail) => {
    fail();
    renderWindow("overpaid", makeProcedure({ id: "source", payment_status: "OVERPAID" }));

    await waitFor(() =>
      expect(toastService.showSilently).toHaveBeenCalledWith("error", expect.any(String)),
    );
    // Read again on the user's click, a failure is a refusal: it has its sound (SND-011).
    vi.mocked(toastService.show).mockClear();
    await userEvent.click(screen.getByRole("button", { name: "Cancel Refund" }));
    expect(toastService.show).toHaveBeenCalledWith("error", expect.any(String));

    vi.mocked(gateway.getLinkedRefund).mockResolvedValue({ success: true, data: LINKED });
    await userEvent.click(screen.getByRole("button", { name: "Cancel Refund" }));

    expect(await screen.findByRole("button", { name: "Cancel the link" })).toBeEnabled();
    expect(gateway.cancelOverpayment).not.toHaveBeenCalled();
  });
});
