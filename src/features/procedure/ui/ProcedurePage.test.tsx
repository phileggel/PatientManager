/// <reference types="vitest/globals" />

import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { act } from "react";
import { vi } from "vitest";
import type { Procedure } from "@/bindings";
import * as gateway from "../api/gateway";
import * as useProcedureDataModule from "../hooks/useProcedureData";
import type { ProcedureRow } from "../model/procedure-row.types";
import ProcedurePage from "./ProcedurePage";

vi.mock("../api/gateway");
vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: vi.fn() },
}));

type ProcedureListProps = {
  rows: Array<{ rowId: string; isOverdue: boolean; patientName: string | null }>;
  onEdit: (row: ProcedureRow) => void;
  onDelete: (id: string) => void;
  onWriteOff: (row: ProcedureRow, action: "write_off" | "undo_write_off") => void;
};

let capturedOnEdit: ((row: ProcedureRow) => void) | null = null;
let capturedOnDelete: ((id: string) => void) | null = null;
let capturedOnWriteOff: ProcedureListProps["onWriteOff"] | null = null;

vi.mock("../hooks/useProcedureData");
vi.mock("./procedure_list/ProcedureList", () => ({
  ProcedureList: ({ rows, onEdit, onDelete, onWriteOff }: ProcedureListProps) => {
    capturedOnEdit = onEdit;
    capturedOnDelete = onDelete;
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

const TODAY = new Date().toISOString().slice(0, 10);

const makeRow = (status: string): ProcedureRow => ({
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
  paymentMethod: "NONE",
  fundReconciliationDate: null,

  confirmedPaymentDate: null,
  paidAmount: null,
  awaitedAmount: null,
  status,
  isOverdue: false,
  writtenOffOn: null,
});

const defaultHookValue = {
  initialRows: [makeRow("CREATED")],
  patients: [],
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
      initialRows: [],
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
      initialRows: [],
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

describe("ProcedurePage — R6: modal mode routing based on blocking status", () => {
  beforeEach(() => {
    capturedOnEdit = null;
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
  });

  test("opens modal in edit mode for non-blocking status", async () => {
    render(<ProcedurePage />);
    await waitFor(() => expect(capturedOnEdit).not.toBeNull());

    act(() => {
      capturedOnEdit?.(makeRow("CREATED"));
    });

    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  test("opens modal in view mode for blocking status RECONCILED", async () => {
    render(<ProcedurePage />);
    await waitFor(() => expect(capturedOnEdit).not.toBeNull());

    act(() => {
      capturedOnEdit?.(makeRow("RECONCILED"));
    });

    // View mode title key is "modal.view_title" — modal should be open
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  test.each([
    "RECONCILED",
    "PARTIALLY_RECONCILED",
    "FUND_PAID",
    "PARTIALLY_FUND_PAID",
    "DIRECTLY_PAID",
  ] as const)("PRO-190: a %s procedure opens in view mode", async (status) => {
    render(<ProcedurePage />);
    await waitFor(() => expect(capturedOnEdit).not.toBeNull());

    act(() => {
      capturedOnEdit?.(makeRow(status));
    });

    expect(screen.getByRole("heading", { name: "View Procedure" })).toBeInTheDocument();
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
        { procedure: procedure("late", "2026-01-10", "CREATED"), is_overdue: true },
        { procedure: procedure("done", "2026-02-10", "RECONCILED"), is_overdue: false },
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
      expect(toastService.show).toHaveBeenCalledWith("error", "Failed to reload procedures"),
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
    const unpaid = (id: string) => ({
      procedure: {
        id,
        patient_id: "p1",
        fund_id: null,
        procedure_type_id: "t1",
        procedure_date: "2026-08-21",
        billed_amount: 50000,
        payment_method: "NONE",
        fund_reconciliation_date: null,
        confirmed_payment_date: null,
        paid_amount: null,
        payment_status: "CREATED",
      } as unknown as Procedure,
      awaited_amount: 50000,
      awaited_from: { kind: "Patient" as const },
    });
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

    test("PRO-344a: the written-off switch lists the written-off procedures and turns the unpaid list off", async () => {
      vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue(defaultHookValue);
      vi.mocked(gateway.getUnpaidProcedures).mockResolvedValue({ success: true, data: [] });
      vi.mocked(gateway.getWrittenOffProcedures).mockResolvedValue({
        success: true,
        data: [
          {
            id: "june",
            patient_id: "p1",
            fund_id: null,
            procedure_type_id: "t1",
            procedure_date: "2026-06-10",
            billed_amount: 45000,
            payment_method: "NONE",
            fund_reconciliation_date: "",
            confirmed_payment_date: "",
            paid_amount: null,
            payment_status: "CREATED",
            written_off_on: "2026-12-12",
          },
        ],
      });
      render(<ProcedurePage />);

      fireEvent.click(screen.getByRole("switch", { name: "Unpaid only" }));
      fireEvent.click(screen.getByRole("switch", { name: "Written off" }));

      await waitFor(() => expect(gateway.getWrittenOffProcedures).toHaveBeenCalled());
      await waitFor(() => expect(screen.getByTestId("row-count").textContent).toBe("1"));
      expect(screen.getByRole("switch", { name: "Unpaid only" })).toHaveAttribute(
        "aria-checked",
        "false",
      );
    });

    test("PRO-340a: asking to write a row off opens the dialog naming its amount and patient", async () => {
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
      initialRows: [{ ...makeRow("CREATED"), patientName: "Hugo", procedureDate: "2028-03-12" }],
    });
    render(<ProcedurePage />);

    fireEvent.change(screen.getByLabelText("Year:"), { target: { value: "2028" } });
    fireEvent.change(screen.getByLabelText("Month:"), { target: { value: "3" } });

    await waitFor(() => expect(screen.getByTestId("patients").textContent).toBe("Hugo"));
  });
});

describe("ProcedurePage — the figures of the rows shown", () => {
  afterEach(() => sessionStorage.clear());

  test("pro_s7 the figures follow the search and the filters", async () => {
    sessionStorage.setItem("procedureSelectedMonth", "12");
    sessionStorage.setItem("procedureSelectedYear", "2026");
    const december = { ...makeRow("CREATED"), procedureDate: "2026-12-14" };
    const claire = { ...december, rowId: "r1", id: "claire", patientName: "Claire" };
    const emma = { ...december, rowId: "r2", id: "emma", patientName: "Emma" };
    vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
      ...defaultHookValue,
      initialRows: [claire, emma],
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

    fireEvent.change(control("procedure-search"), { target: { value: "Claire" } });
    await waitFor(() => expect(figure()).toHaveTextContent("40.00"));

    fireEvent.change(control("status-filter"), { target: { value: "RECONCILED" } });
    await waitFor(() => expect(figure()).toHaveTextContent(/\D0\.00/));
  });
});
