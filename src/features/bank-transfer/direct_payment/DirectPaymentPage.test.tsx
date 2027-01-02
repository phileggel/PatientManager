import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DirectPaymentProcedureCandidate } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makeBankEntry, makeDirectPaymentCandidate } from "@/tests/bank.factory";
import { makePatient } from "@/tests/patient.factory";
import { toastService } from "@/ui/components/snackbar";

vi.mock("./gateway", () => ({
  readDirectPayments: vi.fn(),
  deleteDirectTransfer: vi.fn(),
  getAllEligibleProceduresForDirectPayment: vi.fn(),
  createDirectTransfer: vi.fn(),
  // BSM-072 — the backend's total: 10.00 € per id, so a test reads how many were sent.
  getProceduresTotal: vi.fn(async (ids: string[]) => ({ success: true, data: ids.length * 10000 })),
}));

import { DirectPaymentPage } from "./DirectPaymentPage";
import * as gateway from "./gateway";

const procedure = (
  id: string,
  method: DirectPaymentProcedureCandidate["payment_method"],
  overrides?: Partial<DirectPaymentProcedureCandidate>,
) =>
  makeDirectPaymentCandidate({
    procedure_id: id,
    patient_id: id.split("-")[0],
    payment_method: method,
    awaits_direct_payment: method !== "FUND",
    ...overrides,
  });

const NAMES = { claire: "Claire", hugo: "Hugo", emma: "Emma", ines: "Ines", rose: "Rose" };
const PROCEDURES = [
  procedure("hugo", "CHECK"),
  procedure("emma", "BANK_CARD"),
  procedure("ines-fund", "FUND", { fund_id: "f1" }),
  procedure("ines-check", "CHECK"),
  procedure("rose", "CHECK", { awaits_direct_payment: false }),
  procedure("claire", "CHECK"),
];

const offer = (data: DirectPaymentProcedureCandidate[]) =>
  vi
    .mocked(gateway.getAllEligibleProceduresForDirectPayment)
    .mockResolvedValue({ success: true, data });

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 2, 12, 10) });
  useCacheStore.setState({
    patients: Object.entries(NAMES).map(([id, name], index) => ({
      ...makePatient({ id }),
      name,
      ssn: `000000000000${index}`,
    })),
    funds: [{ id: "f1", fund_identifier: "931", name: "Caisse Nord", temp_id: null }],
    procedureTypes: [{ id: "type-1", name: "Consultation", default_amount: 45000, category: null }],
  });
  offer(PROCEDURES);
  const recorded = makeBankEntry({ id: "e1", transfer_type: "PATIENT_CASH" });
  vi.mocked(gateway.readDirectPayments).mockResolvedValue({ success: true, data: [recorded] });
  vi.mocked(gateway.createDirectTransfer).mockResolvedValue({
    success: true,
    data: { transfer_id: "t1", linked_count: 1 },
  });
});

afterEach(() => {
  vi.useRealTimers();
});

const PREFIX = "direct-payment-awaited-row-";
const rows = () =>
  [...document.querySelectorAll(`[id^=${PREFIX}]`)].map((row) => row.id.slice(PREFIX.length));
const byId = (id: string) => document.getElementById(id) as HTMLInputElement;
const check = (id: string) => byId(`direct-payment-awaited-check-${id}`);
const tick = (id: string) => userEvent.click(check(id));
const search = (text: string) =>
  fireEvent.change(byId("direct-payment-search"), { target: { value: text } });
const record = () => userEvent.click(byId("direct-payment-awaited-record"));
const save = () => userEvent.click(screen.getByRole("button", { name: "Save" }));
const show = (view: "Awaited" | "Recorded") =>
  userEvent.click(screen.getByRole("button", { name: view }));

async function open() {
  render(<DirectPaymentPage />);
  await waitFor(() => expect(rows().length).toBeGreaterThan(0));
}

describe("DirectPaymentPage — what waits for a payment", () => {
  it("dpy_010 opens on it, in the backend's order", async () => {
    await open();
    expect(rows()).toEqual(["hugo", "emma", "ines-check", "claire"]);
    expect(screen.queryByText(/Expected from a fund/)).not.toBeInTheDocument();
  });

  it("bsm_s3_dpy_011_dpy_020_dpy_031 two cheques are paid in together", async () => {
    await open();
    await tick("claire");
    expect(check("emma")).toBeDisabled();
    await tick("hugo");
    expect(screen.getByRole("status")).toHaveTextContent("2 procedures ticked");

    await record();
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent(/Checks of .*20\.00.* in total, for 2 procedures\./);
    expect(within(dialog).queryByText("Payment method")).not.toBeInTheDocument();
    expect(byId("direct-payment-record-date")).toHaveValue("12/03/2026");
    fireEvent.change(byId("direct-payment-record-date"), { target: { value: "10/03/2026" } });
    await save();

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(gateway.createDirectTransfer).toHaveBeenCalledExactlyOnceWith(
      "",
      "2026-03-10",
      "PATIENT_CHECK",
      ["hugo", "claire"],
    );
    expect(toastService.show).toHaveBeenCalledWith("success", "Payment recorded");
    offer([procedure("emma", "BANK_CARD")]);
    act(() => window.dispatchEvent(new Event("procedure_updated")));
    await waitFor(() => expect(rows()).toEqual(["emma"]));
    expect(check("emma")).toBeEnabled();
    expect(screen.getByRole("button", { name: "Record payment" })).toBeDisabled();
  });

  it("names a procedure by its patient, its type and its date", async () => {
    await open();
    expect(check("claire")).toHaveAccessibleName(
      /^Claire \(.*\) Consultation \d{2}\/\d{2}\/\d{4}$/,
    );
  });

  it("bsm_s4_dpy_030a_dpy_031 one of a fund, found apart, goes with any method", async () => {
    await open();
    search("ines");
    expect(rows()).toEqual(["ines-check", "ines-fund"]);
    expect(screen.getByText(/Expected from a fund/)).toBeInTheDocument();
    expect(byId(`${PREFIX}ines-fund`)).toHaveTextContent("Fund 931");

    await tick("ines-fund");
    await tick("ines-check");
    await record();
    await save();

    await waitFor(() => expect(gateway.createDirectTransfer).toHaveBeenCalled());
    const sent = vi.mocked(gateway.createDirectTransfer).mock.calls[0];
    expect(sent?.slice(2)).toEqual(["PATIENT_CHECK", ["ines-fund", "ines-check"]]);
    await waitFor(() => expect(byId("direct-payment-search")).toHaveValue("ines"));
  });

  it("bsm_s6_dpy_030 a written-off one is found by its name or its SSN", async () => {
    await open();
    search(" ROSE ");
    expect(rows()).toEqual(["rose"]);
    search("0000000000004");
    expect(rows()).toEqual(["rose"]);
  });

  it("dpy_021_dpy_032 the window asks the method when only a fund was to pay", async () => {
    await open();
    search("ines");
    await tick("ines-fund");
    await record();

    const methods = screen.getByRole("group", { name: "Payment method" });
    expect(within(methods).getByRole("button", { name: "Check" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("dialog")).toHaveTextContent(/Payment of .*10\.00.* from Ines/);
    await userEvent.click(within(methods).getByRole("button", { name: "Card" }));
    await save();

    await waitFor(() =>
      expect(gateway.createDirectTransfer).toHaveBeenCalledWith(
        "",
        "2026-03-12",
        "PATIENT_CREDIT_CARD",
        ["ines-fund"],
      ),
    );
  });

  it("dpy_033 a ticked one left out by a search stays above, while it is ticked", async () => {
    await open();
    await tick("claire");
    search("hugo");
    expect(rows()).toEqual(["claire", "hugo"]);
    await tick("claire");
    expect(rows()).toEqual(["hugo"]);
  });

  it("bsm_072 the window names no amount while the total is unknown", async () => {
    vi.mocked(gateway.getProceduresTotal).mockReturnValueOnce(new Promise(() => {}));
    await open();
    await tick("claire");
    await record();
    expect(byId("direct-payment-record-date")).toBeInTheDocument();
    expect(byId("direct-payment-record-summary")).not.toBeInTheDocument();
  });

  it("dpy_012 a cancel keeps everything ticked", async () => {
    await open();
    await tick("claire");
    await record();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(check("claire")).toBeChecked();
    expect(gateway.createDirectTransfer).not.toHaveBeenCalled();
  });

  it("dpy_013 a refused date is said under its field", async () => {
    vi.mocked(gateway.createDirectTransfer).mockResolvedValue({
      success: false,
      error: { code: "BankEntryInvalid", reasons: ["DateMissing"] },
    });
    await open();
    await tick("claire");
    await record();
    fireEvent.change(byId("direct-payment-record-date"), { target: { value: "" } });
    await save();

    expect(await screen.findByRole("alert")).toHaveTextContent("Enter the payment date.");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(check("claire")).toBeChecked();
  });

  it("dpy_013 another refusal is said, and the window keeps what it holds", async () => {
    vi.mocked(gateway.createDirectTransfer).mockResolvedValue({
      success: false,
      error: { code: "ProcedureStatusNotCreated", procedure_id: "ines-fund" },
    });
    await open();
    search("ines");
    await tick("ines-fund");
    await record();
    await userEvent.click(byId("direct-payment-record-method-CASH"));
    fireEvent.change(byId("direct-payment-record-date"), { target: { value: "10/03/2026" } });
    await save();

    await waitFor(() =>
      expect(toastService.show).toHaveBeenCalledWith(
        "error",
        "This procedure is no longer in the created state (id: ines-fund)",
      ),
    );
    expect(byId("direct-payment-record-date")).toHaveValue("10/03/2026");
    expect(byId("direct-payment-record-method-CASH")).toHaveAttribute("aria-pressed", "true");
  });

  it("ticket #1344 the window is not closed while the payment is being saved", async () => {
    await open();
    await tick("claire");
    await record();
    vi.mocked(gateway.createDirectTransfer).mockReturnValueOnce(new Promise(() => {}));
    await save();
    const dialog = screen.getByRole("dialog");
    // What the browser sends on Escape.
    fireEvent(dialog, new Event("cancel", { cancelable: true }));

    expect(dialog).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Close" })).toBeDisabled();
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toBeDisabled();
    expect(byId("direct-payment-record-date")).toBeDisabled();
  });

  it("dpy_031a the payment takes the method of what is ticked", async () => {
    await open();
    await tick("emma");
    await record();
    await save();

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(gateway.createDirectTransfer).toHaveBeenCalledExactlyOnceWith(
      "",
      "2026-03-12",
      "PATIENT_CREDIT_CARD",
      ["emma"],
    );
  });

  it("dpy_014 each list keeps its search, and the ticks stay", async () => {
    await open();
    await tick("claire");
    search("claire");

    await show("Recorded");
    expect(byId("direct-payment-search")).toHaveValue("");
    expect(byId("direct-payment-row-e1")).toBeInTheDocument();
    search("cash");
    await show("Awaited");

    expect(byId("direct-payment-search")).toHaveValue("claire");
    expect(check("claire")).toBeChecked();
    await show("Recorded");
    expect(byId("direct-payment-search")).toHaveValue("cash");
  });

  it("dpy_025 says that no payment is recorded", async () => {
    vi.mocked(gateway.readDirectPayments).mockResolvedValue({ success: true, data: [] });
    await open();
    await show("Recorded");
    expect(screen.getByText("No direct payment recorded.")).toBeInTheDocument();
  });

  it("says that nothing waits, and that a search finds nothing", async () => {
    offer([procedure("ines-fund", "FUND")]);
    render(<DirectPaymentPage />);
    expect(await screen.findByText("No payment awaited.")).toBeInTheDocument();
    search("zoe");
    expect(screen.getByText("No procedure matches “zoe”.")).toBeInTheDocument();
  });

  it("says that the procedures cannot be read, and keeps those shown if it happens later", async () => {
    const failure = { success: false, error: { code: "DatabaseError" } } as const;
    vi.mocked(gateway.getAllEligibleProceduresForDirectPayment).mockResolvedValue(failure);
    const { unmount } = render(<DirectPaymentPage />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The procedures could not be loaded.",
    );
    unmount();

    offer(PROCEDURES);
    await open();
    vi.mocked(gateway.getAllEligibleProceduresForDirectPayment).mockResolvedValue(failure);
    act(() => window.dispatchEvent(new Event("procedure_updated")));
    await waitFor(() => expect(toastService.showSilently).toHaveBeenCalled());
    expect(rows()).toHaveLength(4);
  });
});
