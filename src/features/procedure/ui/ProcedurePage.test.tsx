/// <reference types="vitest/globals" />

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { act } from "react";
import { vi } from "vitest";
import type { Procedure } from "@/bindings";
import { makePatient } from "@/tests/patient.factory";
import { makeActions, makeListedProcedure, makeProcedure } from "@/tests/procedure.factory";
import * as gateway from "../api/gateway";
import * as useProcedureDataModule from "../hooks/useProcedureData";
import type { ProcedureRow } from "../model/procedure-row.types";
import ProcedurePage from "./ProcedurePage";

vi.mock("../api/gateway");
vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: vi.fn(), showSilently: vi.fn() },
}));

type ProcedureListProps = {
  rows: Array<{ rowId: string; isOverdue: boolean; patientName: string | null }>;
  onEdit: (row: ProcedureRow) => void;
  onDelete: (id: string) => void;
  onRecordPayment: (row: ProcedureRow) => void;
  onRefund: (row: ProcedureRow, window: "refund" | "link") => void;
  onWriteOff: (row: ProcedureRow, action: "write_off" | "undo_write_off") => void;
};

let capturedOnEdit: ((row: ProcedureRow) => void) | null = null;
let capturedOnDelete: ((id: string) => void) | null = null;
let capturedOnRecordPayment: ProcedureListProps["onRecordPayment"] | null = null;
let capturedOnRefund: ProcedureListProps["onRefund"] | null = null;
let capturedOnWriteOff: ProcedureListProps["onWriteOff"] | null = null;

vi.mock("../hooks/useProcedureData");
vi.mock("./procedure_list/ProcedureList", () => ({
  ProcedureList: ({
    rows,
    onEdit,
    onDelete,
    onRecordPayment,
    onRefund,
    onWriteOff,
  }: ProcedureListProps) => {
    capturedOnEdit = onEdit;
    capturedOnDelete = onDelete;
    capturedOnRecordPayment = onRecordPayment;
    capturedOnRefund = onRefund;
    capturedOnWriteOff = onWriteOff;
    return (
      <div data-testid="procedure-list">
        <div data-testid="row-count">{rows.length}</div>
        <div data-testid="overdue-count">{rows.filter((r) => r.isOverdue).length}</div>
        <div data-testid="patients">{rows.map((r) => r.patientName).join(",")}</div>
      </div>
    );
  },
}));

const WINDOW_IDS = { refund: "record-overpayment-modal", link: "link-refund-modal" };

const TODAY = new Date().toISOString().slice(0, 10);

const makeRow = (status: string, actions = makeActions()): ProcedureRow => ({
  rowId: "r1",
  isDraft: false,
  draftPeriod: null,
  id: "proc1",
  patientId: "p1",
  patientName: "Alice",
  ssn: null,
  fundId: null,
  fundIdentifier: null,
  fundName: null,
  procedureTypeId: "t1",
  procedureName: "Consultation",
  procedureDate: TODAY,
  billedAmount: 50,
  payment: { method: "FUND", date: null },
  isPaidByOwnCash: false,
  fundReconciliationDate: null,
  awaitedAmount: 50,
  awaitedFrom: { kind: "Patient" },
  actions,
  status,
  isOverdue: false,
  writtenOffOn: null,
  procedure: makeProcedure(),
});

const named = (id: string, name: string) => ({ ...makePatient({ id }), name, ssn: null });
const makeLine = (overrides?: Partial<Procedure>) =>
  makeListedProcedure(makeProcedure({ patient_id: "p1", procedure_date: TODAY, ...overrides }));

const defaultHookValue = {
  initialLines: [makeLine()],
  patients: [named("p1", "Alice"), named("p2", "Bob")],
  funds: [],
  procedureTypes: [],
  isLoading: false,
  error: null,
  deleteRow: vi.fn(),
};

const NO_STATISTICS = {
  patient_count: 0,
  procedure_count: 0,
  billed_total: 0,
  received_total: 0,
  awaited_total: 0,
};

beforeEach(() => {
  vi.mocked(gateway.getProcedureStatistics).mockResolvedValue({
    success: true,
    data: NO_STATISTICS,
  });
});

describe("ProcedurePage", () => {
  test("renders procedure list with rows from useProcedureData", async () => {
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);

    render(<ProcedurePage />);

    await waitFor(() => expect(screen.getByTestId("procedure-list")).toBeInTheDocument());
    expect(screen.getByTestId("row-count").textContent).not.toBe("0");
  });

  test("shows loading state while data is being fetched", () => {
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
      initialLines: [],
      patients: [],
      funds: [],
      procedureTypes: [],
      isLoading: true,
      error: null,
      deleteRow: vi.fn(),
    });

    render(<ProcedurePage />);
    expect(screen.getByText("Loading procedures...")).toBeInTheDocument();
  });

  test("shows error state when data loading fails", () => {
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
      initialLines: [],
      patients: [],
      funds: [],
      procedureTypes: [],
      isLoading: false,
      error: "Network error",
      deleteRow: vi.fn(),
    });

    render(<ProcedurePage />);
    expect(screen.getByText("Error loading data")).toBeInTheDocument();
    expect(screen.getByText("Network error")).toBeInTheDocument();
  });
});

test("PRC-S12: a patient corrected is renamed in the list, no procedure read again", async () => {
  vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
  const { rerender } = render(<ProcedurePage />);
  await waitFor(() => expect(screen.getByTestId("patients").textContent).toBe("Alice"));
  vi.mocked(gateway.readAllProcedures).mockClear();

  vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
    ...defaultHookValue,
    patients: [named("p1", "Alicia")],
  });
  rerender(<ProcedurePage />);

  expect(screen.getByTestId("patients").textContent).toBe("Alicia");
  expect(gateway.readAllProcedures).not.toHaveBeenCalled();
});

describe("ProcedurePage — R6: the window's mode follows what may be done", () => {
  beforeEach(() => {
    capturedOnEdit = null;
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
  });

  test("opens modal in edit mode for a procedure that may be edited", async () => {
    render(<ProcedurePage />);
    await waitFor(() => expect(capturedOnEdit).not.toBeNull());

    act(() => {
      capturedOnEdit?.(makeRow("CREATED"));
    });

    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  test.each([
    ["REF-010", "refund"],
    ["REF-250", "link"],
  ] as const)("%s: a %s asked from a row opens its window alone", async (_rule, openWindow) => {
    render(<ProcedurePage />);
    await waitFor(() => expect(screen.getByTestId("procedure-list")).toBeInTheDocument());

    act(() => {
      capturedOnRefund?.(makeRow("OVERPAID"), openWindow);
    });

    const windows = screen.getAllByRole("dialog");
    expect(windows.map((opened) => opened.id)).toEqual([WINDOW_IDS[openWindow]]);
  });

  test("PRO-190: a procedure the backend does not let edit opens in view mode", async () => {
    render(<ProcedurePage />);
    await waitFor(() => expect(capturedOnEdit).not.toBeNull());

    act(() => {
      capturedOnEdit?.(makeRow("CREATED", makeActions({ can_edit: false })));
    });

    expect(screen.getByRole("heading", { name: "View Procedure" })).toBeInTheDocument();
  });

  test.each([
    ["REF-010", { can_refund: true }, "Refund"],
    ["REF-250", { can_link: true }, "Link to a procedure"],
  ])("%s: the window offers what the row lets do (%o)", async (_rule, offered, button) => {
    render(<ProcedurePage />);
    await waitFor(() => expect(capturedOnEdit).not.toBeNull());

    act(() => {
      capturedOnEdit?.(makeRow("FUND_PAID", makeActions({ can_edit: false, ...offered })));
    });

    expect(screen.getByRole("button", { name: button })).toBeInTheDocument();
  });

  test("opens modal in overpaid mode for OVERPAID status (REF-190)", async () => {
    render(<ProcedurePage />);
    await waitFor(() => expect(capturedOnEdit).not.toBeNull());
    act(() => {
      capturedOnEdit?.(makeRow("OVERPAID"));
    });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  test("opens modal in refund mode for OVERPAYMENT_REFUND status (REF-200)", async () => {
    render(<ProcedurePage />);
    await waitFor(() => expect(capturedOnEdit).not.toBeNull());
    act(() => {
      capturedOnEdit?.(makeRow("OVERPAYMENT_REFUND"));
    });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});

// --- Reload + delete behavior ---

describe("ProcedurePage — reloadRows + delete flow", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
  });

  test("procedure_updated event triggers reloadRows; success applies returned rows", async () => {
    vi.mocked(gateway.readAllProcedures).mockResolvedValue({ success: true, data: [] });

    render(<ProcedurePage />);
    await waitFor(() => expect(screen.getByTestId("procedure-list")).toBeInTheDocument());

    await act(async () => {
      window.dispatchEvent(new Event("procedure_updated"));
    });

    await waitFor(() => expect(gateway.readAllProcedures).toHaveBeenCalled());
  });

  test("DEBT-063 (PRO-310): rows reloaded after procedure_updated keep their overdue mark", async () => {
    const procedure = (id: string, date: string, status: string) =>
      ({
        id,
        patient_id: "p1",
        fund_id: null,
        procedure_type_id: "t1",
        procedure_date: date,
        billed_amount: 50000,
        payment_method: "NONE",
        fund_reconciliation_date: null,
        confirmed_payment_date: null,
        paid_amount: null,
        payment_status: status,
      }) as unknown as Procedure;
    vi.mocked(gateway.readAllProcedures).mockResolvedValue({
      success: true,
      data: [
        makeListedProcedure(procedure("late", "2026-01-10", "CREATED"), { is_overdue: true }),
        makeListedProcedure(procedure("done", "2026-02-10", "RECONCILED")),
      ],
    });

    // January 2026 shows the late procedure.
    sessionStorage.setItem("procedureSelectedMonth", "1");
    sessionStorage.setItem("procedureSelectedYear", "2026");
    render(<ProcedurePage />);
    await waitFor(() => expect(screen.getByTestId("procedure-list")).toBeInTheDocument());

    await act(async () => {
      window.dispatchEvent(new Event("procedure_updated"));
    });

    await waitFor(() => expect(gateway.readAllProcedures).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByTestId("row-count")).toHaveTextContent("1"));
    expect(screen.getByTestId("overdue-count")).toHaveTextContent("1");
    sessionStorage.clear();
  });

  test("procedure_updated event surfaces an error toast when readAllProcedures fails", async () => {
    vi.mocked(gateway.readAllProcedures).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });
    const { toastService } = await import("@/ui/components/snackbar");

    render(<ProcedurePage />);
    await waitFor(() => expect(screen.getByTestId("procedure-list")).toBeInTheDocument());

    await act(async () => {
      window.dispatchEvent(new Event("procedure_updated"));
    });

    await waitFor(() =>
      expect(toastService.showSilently).toHaveBeenCalledWith(
        "error",
        "Failed to reload procedures",
      ),
    );
  });

  test("delete confirmation: confirm calls deleteRow then reloadRows", async () => {
    const deleteRow = vi.fn().mockResolvedValue(undefined);
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
      ...defaultHookValue,
      deleteRow,
    });
    vi.mocked(gateway.readAllProcedures).mockResolvedValue({ success: true, data: [] });

    render(<ProcedurePage />);
    await waitFor(() => expect(screen.getByTestId("procedure-list")).toBeInTheDocument());

    // Trigger delete via captured onDelete handler from mocked ProcedureList.
    act(() => {
      capturedOnDelete?.("proc1");
    });

    // Dialog opens — click Confirm.
    const confirmBtn = await screen.findByRole("button", { name: "Delete" });
    await act(async () => {
      fireEvent.click(confirmBtn);
    });

    await waitFor(() => expect(deleteRow).toHaveBeenCalledWith("proc1"));
    await waitFor(() => expect(gateway.readAllProcedures).toHaveBeenCalled());
  });

  test("PRC-044: the question says that the procedure's own cash payment goes with it", async () => {
    const paid = makeListedProcedure(
      makeProcedure({ patient_id: "p1", procedure_date: TODAY, billed_amount: 45000 }),
      { is_paid_by_own_cash: true },
    );
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
      ...defaultHookValue,
      initialLines: [paid],
    });
    render(<ProcedurePage />);
    await waitFor(() => expect(screen.getByTestId("row-count")).toHaveTextContent("1"));

    act(() => {
      capturedOnDelete?.(paid.procedure.id);
    });

    expect(
      await screen.findByText(/Its cash payment of .*45\.00.* will be deleted with it\./),
    ).toBeInTheDocument();
  });

  test("delete confirmation: failure surfaces an error toast", async () => {
    const deleteRow = vi.fn().mockRejectedValue(new Error("blocked"));
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
      ...defaultHookValue,
      deleteRow,
    });
    const { toastService } = await import("@/ui/components/snackbar");

    render(<ProcedurePage />);
    await waitFor(() => expect(screen.getByTestId("procedure-list")).toBeInTheDocument());

    act(() => {
      capturedOnDelete?.("proc1");
    });

    const confirmBtn = await screen.findByRole("button", { name: "Delete" });
    await act(async () => {
      fireEvent.click(confirmBtn);
    });

    await waitFor(() =>
      expect(toastService.show).toHaveBeenCalledWith("error", "Failed to delete procedure"),
    );
  });

  test("#494: the unpaid switch lists the unpaid procedures the backend reads", async () => {
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
    const unpaid = (id: string) => makeListedProcedure(makeProcedure({ id }));
    vi.mocked(gateway.getUnpaidProcedures).mockResolvedValue({
      success: true,
      data: [unpaid("u1"), unpaid("u2")],
    });
    render(<ProcedurePage />);
    await waitFor(() => expect(screen.getByTestId("procedure-list")).toBeInTheDocument());

    fireEvent.click(document.getElementById("procedure-unpaid-switch") as HTMLElement);

    await waitFor(() => expect(screen.getByTestId("row-count").textContent).toBe("2"));
    expect(gateway.getUnpaidProcedures).toHaveBeenCalled();
  });

  describe("#597 — write-off", () => {
    afterEach(() => sessionStorage.clear());

    const choose = (value: string) =>
      fireEvent.change(screen.getByRole("combobox", { name: "Status" }), { target: { value } });
    const monthShown = () =>
      ["month-selector", "year-selector"].map(
        (id) => (document.getElementById(id) as HTMLSelectElement | null)?.value,
      );

    test("PRC-S10, PRC-015: the losses are a choice of the status list, whatever their month; another choice shows the month again", async () => {
      sessionStorage.setItem("procedureSelectedMonth", "12");
      sessionStorage.setItem("procedureSelectedYear", "2025");
      sessionStorage.setItem("procedureUnpaidOnly", "true");
      vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
        ...defaultHookValue,
        initialLines: [
          makeLine({ id: "a", procedure_date: "2025-12-03" }),
          makeLine({
            id: "b",
            patient_id: "p2",
            procedure_date: "2025-12-04",
            payment_status: "RECONCILED",
          }),
        ],
      });
      vi.mocked(gateway.getUnpaidProcedures).mockResolvedValue({ success: true, data: [] });
      const loss = (id: string, procedure_date: string) =>
        makeListedProcedure(makeProcedure({ id, procedure_date, written_off_on: "2025-12-12" }));
      vi.mocked(gateway.getWrittenOffProcedures).mockResolvedValue({
        success: true,
        data: [loss("june", "2025-06-10"), loss("september", "2025-09-10")],
      });
      render(<ProcedurePage />);

      choose("WRITTEN_OFF");

      await waitFor(() => expect(screen.getByTestId("row-count").textContent).toBe("2"));
      expect(monthShown()).toEqual([undefined, undefined]);
      expect(screen.getByRole("switch", { name: "Unpaid only" })).toHaveAttribute(
        "aria-checked",
        "false",
      );

      choose("RECONCILED");
      expect(monthShown()).toEqual(["12", "2025"]);
      expect(screen.getByTestId("patients").textContent).toBe("Bob");

      choose("");
      expect(screen.getByTestId("patients").textContent).toBe("Alice,Bob");
    });

    test("PRC-017: an arrow shows the month beside, none past the years offered", async () => {
      sessionStorage.setItem("procedureSelectedMonth", "12");
      sessionStorage.setItem("procedureSelectedYear", "2024");
      vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
        ...defaultHookValue,
        initialLines: [makeLine({ procedure_date: "2025-12-03" })],
      });
      render(<ProcedurePage />);
      const arrow = (name: string) => screen.getByRole("button", { name });

      fireEvent.click(arrow("Next month"));
      expect(monthShown()).toEqual(["1", "2025"]);
      fireEvent.click(arrow("Previous month"));
      expect(monthShown()).toEqual(["12", "2024"]);

      fireEvent.change(document.getElementById("month-selector") as HTMLElement, {
        target: { value: "1" },
      });
      expect(arrow("Previous month")).toBeDisabled();
    });

    test("PRC-015: the unpaid list takes the place of the losses, with every status", async () => {
      sessionStorage.setItem("procedureWrittenOffOnly", "true");
      vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
      vi.mocked(gateway.getUnpaidProcedures).mockResolvedValue({ success: true, data: [] });
      vi.mocked(gateway.getWrittenOffProcedures).mockResolvedValue({ success: true, data: [] });
      render(<ProcedurePage />);
      const status = screen.getByRole<HTMLSelectElement>("combobox", { name: "Status" });
      expect(status.value).toBe("WRITTEN_OFF");

      fireEvent.click(screen.getByRole("switch", { name: "Unpaid only" }));

      expect(status.value).toBe("");
      await waitFor(() => expect(gateway.getUnpaidProcedures).toHaveBeenCalled());
    });

    test("PRO-340: asking to write a row off opens the dialog naming its amount and patient", async () => {
      vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
      render(<ProcedurePage />);
      await waitFor(() => expect(capturedOnWriteOff).not.toBeNull());

      act(() => capturedOnWriteOff?.(makeRow("CREATED"), "write_off"));

      expect(screen.getByText("Write off?")).toBeInTheDocument();
      const message = screen.getByText(/awaited for Alice's procedure/);
      expect(message.textContent).toMatch(/^The .*50.00.* awaited for Alice's procedure of /);
    });
  });
});

describe("ProcedurePage — PRC-019: a payment recorded from a row", () => {
  test("the payment is that of the procedure as recorded, then the list is read again", async () => {
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
    vi.mocked(gateway.readAllProcedures).mockResolvedValue({ success: true, data: [makeLine()] });
    vi.mocked(gateway.updateAndPayProcedure).mockResolvedValue({ success: true, data: true });
    render(<ProcedurePage />);
    const procedure = makeProcedure({ expected_payment_method: "CHECK" });
    act(() => capturedOnRecordPayment?.({ ...makeRow("CREATED"), procedure }));

    const asked = screen.getByRole("dialog", { name: "Record payment" });
    fireEvent.click(within(asked).getByRole("button", { name: "Save" }));

    await waitFor(() => expect(gateway.readAllProcedures).toHaveBeenCalledOnce());
    expect(asked).not.toBeInTheDocument();
    expect(gateway.updateAndPayProcedure).toHaveBeenCalledWith(
      {
        id: "procedure-1",
        patient_id: "patient-1",
        fund_id: "fund-1",
        procedure_type_id: "procedure-type-1",
        procedure_date: "2026-01-15",
        billed_amount: 50000,
        expected_payment_method: "CHECK",
      },
      expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/),
    );
  });

  test("a cancel leaves the list, nothing sent", () => {
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
    vi.mocked(gateway.updateAndPayProcedure).mockClear();
    render(<ProcedurePage />);
    const procedure = makeProcedure({ expected_payment_method: "CHECK" });
    act(() => capturedOnRecordPayment?.({ ...makeRow("CREATED"), procedure }));

    const asked = screen.getByRole("dialog", { name: "Record payment" });
    fireEvent.click(within(asked).getByRole("button", { name: "Cancel" }));

    expect(asked).not.toBeInTheDocument();
    expect(gateway.updateAndPayProcedure).not.toHaveBeenCalled();
  });
});

describe("ProcedurePage — a procedure of a later year (#1162)", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 26) });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  test("its year is offered, and shows it", async () => {
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
      ...defaultHookValue,
      initialLines: [makeLine({ procedure_date: "2028-03-12" })],
    });
    render(<ProcedurePage />);

    fireEvent.change(screen.getByLabelText("Year"), { target: { value: "2028" } });
    fireEvent.change(screen.getByLabelText("Month"), { target: { value: "3" } });

    await waitFor(() => expect(screen.getByTestId("patients").textContent).toBe("Alice"));
  });
});

describe("ProcedurePage — the figures of the rows shown", () => {
  afterEach(() => sessionStorage.clear());

  test("pro_s7 the figures follow the search and the filters", async () => {
    sessionStorage.setItem("procedureSelectedMonth", "12");
    sessionStorage.setItem("procedureSelectedYear", "2026");
    const december = { procedure_date: "2026-12-14" };
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
      ...defaultHookValue,
      initialLines: [
        makeLine({ ...december, id: "claire", patient_id: "p1" }),
        makeLine({ ...december, id: "emma", patient_id: "p2" }),
      ],
    });
    const awaited: Record<string, number> = { claire: 40_000, emma: 60_000 };
    vi.mocked(gateway.getProcedureStatistics).mockImplementation(async (ids) => ({
      success: true,
      data: {
        ...NO_STATISTICS,
        awaited_total: ids.reduce((sum, id) => sum + (awaited[id] ?? 0), 0),
      },
    }));
    const figure = () => document.getElementById("procedure-summary-awaited");
    const control = (id: string) => document.getElementById(id) as HTMLElement;

    render(<ProcedurePage />);
    await waitFor(() => expect(figure()).toHaveTextContent("100.00"));

    fireEvent.change(control("procedure-search"), { target: { value: "Alice" } });
    await waitFor(() => expect(figure()).toHaveTextContent("40.00"));

    fireEvent.change(control("status-filter"), { target: { value: "RECONCILED" } });
    await waitFor(() => expect(figure()).toHaveTextContent(/\D0\.00/));
  });
});

describe("ProcedurePage — PRC-010: Ctrl+N adds a procedure", () => {
  const press = (key: string, modifiers = { ctrlKey: true }) =>
    fireEvent.keyDown(document.body, { key, ...modifiers });
  const titles = () => screen.queryAllByRole("heading", { name: "Add Procedure" });

  beforeEach(() => {
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
    render(<ProcedurePage />);
  });

  test("opens the window that adds a procedure", () => {
    const isLeftToTheBrowser = press("n");

    expect(titles()).toHaveLength(1);
    expect(isLeftToTheBrowser).toBe(false);
  });

  test("does nothing for N alone, nor while a window is open", () => {
    press("n", { ctrlKey: false });
    expect(titles()).toHaveLength(0);

    act(() => capturedOnEdit?.(makeRow("CREATED")));
    press("n");

    expect(titles()).toHaveLength(0);
  });
});
