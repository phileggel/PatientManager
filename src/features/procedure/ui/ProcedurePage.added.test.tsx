import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Procedure } from "@/bindings";
import { makeListedProcedure, makeProcedure } from "@/tests/procedure.factory";
import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../api/gateway";
import * as useProcedureDataModule from "../hooks/useProcedureData";
import ProcedurePage from "./ProcedurePage";

vi.mock("../api/gateway");
vi.mock("../hooks/useProcedureData");
vi.mock("@/ui/components/snackbar/toastService", () => ({
  toastService: { show: vi.fn(), showSilently: vi.fn() },
}));

type AddWindow = {
  onAdded: (procedure: Procedure) => void;
  onClose: (isJustAdded: boolean) => void;
};
let addWindow: AddWindow;
// Its own tests play the window: here it only says what it added, and that it closes.
vi.mock("./add_procedure_modal/AddProcedureModal", () => ({
  AddProcedureModal: (props: AddWindow) => {
    addWindow = props;
    return null;
  },
}));

let leavePage: () => void;
const scrolledTo: string[] = [];
const row = (id: string) => document.getElementById(`procedure-row-${id}`);
const highlighted = () =>
  screen
    .getAllByRole("row")
    .filter((line) => line.classList.contains("m3-tr-selected"))
    .map((line) => line.id);
const control = (id: string) => document.getElementById(id) as HTMLInputElement;
const change = (id: string, value: string) => fireEvent.change(control(id), { target: { value } });
const lastMessage = () => vi.mocked(toastService.show).mock.calls.at(-1);

/** Adds the procedures dated so, `new-1` first, then closes the window. */
async function add(dates: string[], isJustAdded = true) {
  fireEvent.click(control("fab-create-procedure"));
  const procedures = dates.map((procedure_date, index) =>
    makeProcedure({ id: `new-${index + 1}`, procedure_date }),
  );
  vi.mocked(gateway.readAllProcedures).mockResolvedValue({
    success: true,
    data: [makeProcedure({ id: "old", procedure_date: "2026-12-01" }), ...procedures].map(
      (procedure) => makeListedProcedure(procedure),
    ),
  });
  await act(async () => {
    for (const procedure of procedures) addWindow.onAdded(procedure);
    addWindow.onClose(isJustAdded);
  });
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 28, 9) });
  sessionStorage.clear();
  scrolledTo.length = 0;
  vi.spyOn(HTMLElement.prototype, "scrollIntoView").mockImplementation(function (
    this: HTMLElement,
  ) {
    scrolledTo.push(this.id);
  });
  vi.mocked(toastService.show).mockClear();
  vi.mocked(gateway.getProcedureStatistics).mockResolvedValue({
    success: true,
    data: {
      patient_count: 0,
      procedure_count: 0,
      billed_total: 0,
      received_total: 0,
      awaited_total: 0,
    },
  });
  vi.mocked(useProcedureDataModule.useProcedureData).mockReturnValue({
    initialLines: [],
    patients: [],
    funds: [],
    procedureTypes: [],
    isLoading: false,
    error: null,
    deleteRow: vi.fn(),
  });
  ({ unmount: leavePage } = render(<ProcedurePage />));
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("ProcedurePage — a procedure just added is easy to find (#1242)", () => {
  it("goes to the new row, which stands out for a moment", async () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 28, 9) });
    await add(["2026-12-28"]);

    expect(highlighted()).toEqual(["procedure-row-new-1"]);
    expect(scrolledTo).toEqual(["procedure-row-new-1"]);
    expect(lastMessage()).toEqual(["success", "Procedure added successfully!"]);

    act(() => void vi.advanceTimersByTime(5000));
    expect(highlighted()).toEqual([]);
  });

  it("highlights the whole series once the window closes, and goes to the last one", async () => {
    await add(["2026-12-27", "2026-12-05"], false);

    expect(highlighted().toSorted()).toEqual(["procedure-row-new-1", "procedure-row-new-2"]);
    expect(scrolledTo).toEqual(["procedure-row-new-2"]);
    expect(toastService.show).not.toHaveBeenCalled();
  });

  it("says that the date is outside the month shown, and shows the row when asked", async () => {
    await add(["2026-11-30"]);

    expect(lastMessage()?.[1]).toMatch(/^Procedure added on .*2026, outside the month shown\.$/);
    expect(control("month-selector").value).toBe("12");
    expect(row("new-1")).toBeNull();

    act(() => lastMessage()?.[2]?.onClick());

    expect(control("month-selector").value).toBe("11");
    expect(highlighted()).toEqual(["procedure-row-new-1"]);
    expect(scrolledTo).toEqual(["procedure-row-new-1"]);
  });

  it("takes its offer back once the page is left", async () => {
    await add(["2026-11-30"]);
    expect(lastMessage()?.[2]?.signal?.aborted).toBe(false);

    leavePage();

    expect(lastMessage()?.[2]?.signal?.aborted).toBe(true);
  });

  it.each([
    ["the search", "procedure-search", "nobody"],
    ["the status", "status-filter", "RECONCILED"],
  ])("says that %s hides the row, and clears it when asked", async (_, id, value) => {
    change(id, value);
    await add(["2026-12-28"]);

    expect(lastMessage()?.[1]).toBe("Procedure added, hidden by the search or the filters.");
    expect(control(id).value).toBe(value);

    act(() => lastMessage()?.[2]?.onClick());

    expect(control(id).value).toBe("");
    expect(highlighted()).toEqual(["procedure-row-new-1"]);
  });

  it("waits for the unpaid list to be read again before it says whether the row is there", async () => {
    vi.mocked(gateway.getUnpaidProcedures).mockResolvedValue({ success: true, data: [] });
    fireEvent.click(control("procedure-unpaid-switch"));
    await waitFor(() => expect(gateway.getUnpaidProcedures).toHaveBeenCalledTimes(1));
    vi.mocked(gateway.getUnpaidProcedures).mockResolvedValue({
      success: true,
      data: [makeListedProcedure(makeProcedure({ id: "new-1", procedure_date: "2026-12-28" }))],
    });

    await add(["2026-12-28"]);

    await waitFor(() => expect(highlighted()).toEqual(["procedure-row-new-1"]));
    expect(vi.mocked(toastService.show).mock.calls).toEqual([
      ["success", "Procedure added successfully!"],
    ]);
  });

  it("still says that it is added when the list cannot be read again", async () => {
    fireEvent.click(control("fab-create-procedure"));
    vi.mocked(gateway.readAllProcedures).mockResolvedValue({
      success: false,
      error: { code: "DatabaseError" },
    });
    await act(async () => {
      addWindow.onAdded(makeProcedure({ id: "new-1" }));
      addWindow.onClose(true);
    });

    expect(lastMessage()).toEqual(["success", "Procedure added successfully!"]);
  });

  it("does nothing when the window closes with nothing added", async () => {
    fireEvent.click(control("fab-create-procedure"));
    await act(async () => addWindow.onClose(false));

    expect(toastService.show).not.toHaveBeenCalled();
    expect(scrolledTo).toEqual([]);
  });
});
