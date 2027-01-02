/// <reference types="vitest/globals" />

import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { useEditedPatientStore } from "@/infra/patient/editedPatientStore";
import { makeActions, makeProcedure, makeProcedureRow } from "@/tests/procedure.factory";
import { ProcedureList } from "./ProcedureList";

const handlers = {
  onEdit: vi.fn(),
  onDelete: vi.fn(),
  onRecordPayment: vi.fn(),
  onRefund: vi.fn(),
  onWriteOff: vi.fn(),
};

const patientNames = () => screen.getAllByTitle(/^(Alice|Bob)$/).map((name) => name.textContent);
const openMenu = () => userEvent.click(screen.getByRole("button", { name: "More actions" }));
const entry = (name: string) => screen.getByRole("menuitem", { name });

describe("ProcedureList", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({ bankAccounts: [] });
  });

  test("renders empty-state row when rows are empty (unfiltered)", () => {
    render(<ProcedureList rows={[]} {...handlers} />);
    expect(screen.getByText("No procedures for this period")).toBeInTheDocument();
  });

  test("renders filter-empty message when isFiltered is true and rows are empty", () => {
    render(<ProcedureList rows={[]} isFiltered {...handlers} />);
    expect(screen.getByText("No results matching your search")).toBeInTheDocument();
  });

  test("renders one row per ProcedureRow with patient name and amount", () => {
    const rows = [
      makeProcedureRow({
        rowId: "r1",
        patientName: "Alice",
        ssn: "1234567890123",
        billedAmount: 50,
        status: "CREATED",
      }),
    ];
    render(<ProcedureList rows={rows} {...handlers} />);
    expect(screen.getByText("Alice")).toBeInTheDocument();
    expect(screen.getByText("(1234567890123)")).toBeInTheDocument();
  });

  test("renders '—' placeholders when nullable row fields are null", () => {
    const rows = [
      makeProcedureRow({
        rowId: "r-null",
        patientName: null,
        ssn: null,
        fundIdentifier: null,
        fundName: null,
        procedureName: null,
        procedureDate: null,
        billedAmount: 0,
        fundReconciliationDate: null,
        status: "CREATED",
      }),
    ];
    render(<ProcedureList rows={rows} {...handlers} />);
    // Each null cell renders an em-dash placeholder
    expect(screen.getAllByText("—").length).toBeGreaterThanOrEqual(4);
  });

  test("PRC-014: Enter on a row opens it, Enter on one of its buttons does not", () => {
    const row = makeProcedureRow({ id: "proc-1" });
    render(<ProcedureList rows={[row]} {...handlers} />);

    const line = document.getElementById("procedure-row-proc-1") as HTMLElement;
    expect(line.tabIndex).toBe(0);
    fireEvent.keyDown(screen.getByRole("button", { name: "Delete procedure" }), { key: "Enter" });
    expect(handlers.onEdit).not.toHaveBeenCalled();

    // Kept from the window it opens, which would take the same key.
    expect(fireEvent.keyDown(line, { key: "Enter" })).toBe(false);
    expect(handlers.onEdit).toHaveBeenCalledWith(row);
  });

  test("the menu of a row opens the procedure", async () => {
    const row = makeProcedureRow();
    render(<ProcedureList rows={[row]} {...handlers} />);
    await openMenu();
    await userEvent.click(entry("Edit procedure"));
    expect(handlers.onEdit).toHaveBeenCalledWith(row);
  });

  test("the menu of a row opens its patient's window", async () => {
    render(<ProcedureList rows={[makeProcedureRow({ patientId: "lea" })]} {...handlers} />);
    await openMenu();
    await userEvent.click(entry("Edit patient"));
    expect(useEditedPatientStore.getState().patientId).toBe("lea");
    expect(handlers.onEdit).not.toHaveBeenCalled();
  });

  test.each([
    ["refund", "can_refund", "Refund"],
    ["link", "can_link", "Link to a procedure"],
  ] as const)(
    "REF-010, REF-250: the menu offers a %s when the backend does",
    async (window, can, name) => {
      useCacheStore.setState({ bankAccounts: [{ id: "a" }] as never });
      const row = makeProcedureRow({ actions: makeActions({ [can]: true }) });
      render(<ProcedureList rows={[row]} {...handlers} />);
      await openMenu();
      expect(screen.getAllByRole("menuitem")).toHaveLength(4);
      await userEvent.click(entry(name));
      expect(handlers.onRefund).toHaveBeenCalledWith(row, window);
    },
  );

  test("REF-070: with no bank account a refund is greyed", async () => {
    const row = makeProcedureRow({ actions: makeActions({ can_refund: true }) });
    render(<ProcedureList rows={[row]} {...handlers} />);
    await openMenu();
    expect(entry("Refund")).toHaveAttribute("aria-disabled", "true");
    expect(entry("Refund").title).toMatch(/bank account/);
  });

  test.each([
    ["a check awaited", {}, true],
    ["a card awaited", { expected_payment_method: "BANK_CARD" }, true],
    ["a written-off one", { written_off_on: "2026-12-20" }, true],
    ["a fund awaited", { expected_payment_method: "FUND" }, false],
    ["cash awaited", { expected_payment_method: "CASH" }, false],
    ["nothing billed", { billed_amount: 0 }, false],
    ["a paid one", { payment_status: "DIRECTLY_PAID" }, false],
  ] as const)(
    "PRC-038: the payment of a row is recorded or greyed: %s",
    (_, recorded, isOffered) => {
      const procedure = makeProcedure({ expected_payment_method: "CHECK", ...recorded });
      const row = makeProcedureRow({ procedure });
      render(<ProcedureList rows={[row]} {...handlers} />);
      const button = screen.getByRole("button", { name: "Record payment" });
      expect(button.hasAttribute("disabled")).toBe(!isOffered);
      fireEvent.click(button);
      expect(handlers.onRecordPayment.mock.calls).toEqual(isOffered ? [[row]] : []);
    },
  );

  test("clicking delete button invokes onDelete with the row id when non-blocking", () => {
    const onDelete = vi.fn();
    const row = makeProcedureRow({
      rowId: "r1",
      id: "proc-1",
      patientName: "Alice",
      status: "CREATED",
    });
    render(<ProcedureList rows={[row]} {...handlers} onDelete={onDelete} />);
    fireEvent.click(screen.getByRole("button", { name: "Delete procedure" }));
    expect(onDelete).toHaveBeenCalledWith("proc-1");
  });

  test("PRO-030A: a procedure the backend does not let delete has its button disabled", () => {
    const onDelete = vi.fn();
    const row = makeProcedureRow({
      rowId: "r1",
      id: "proc-1",
      patientName: "Alice",
      actions: makeActions({ can_delete: false }),
    });
    render(<ProcedureList rows={[row]} {...handlers} onDelete={onDelete} />);
    const deleteBtn = screen.getByRole("button", { name: "Delete procedure" });
    expect(deleteBtn).toBeDisabled();
    fireEvent.click(deleteBtn);
    expect(onDelete).not.toHaveBeenCalled();
  });

  test("clicking the patient header sorts the rows by patient", () => {
    const rows = [
      makeProcedureRow({ rowId: "r-b", patientName: "Bob", status: "CREATED" }),
      makeProcedureRow({ rowId: "r-a", patientName: "Alice", status: "CREATED" }),
    ];
    render(<ProcedureList rows={rows} {...handlers} />);
    const patientHeader = screen.getByText("Patient").closest("th");
    expect(patientHeader).not.toBeNull();
    fireEvent.click(patientHeader as Element);
    expect(patientNames()).toEqual(["Alice", "Bob"]);
  });

  test("PRO-170: on opening only the date header shows the sort, ascending, then descending", () => {
    const rows = [
      makeProcedureRow({ rowId: "r-b", patientName: "Bob", procedureDate: "2026-03-10" }),
      makeProcedureRow({ rowId: "r-a", patientName: "Alice", procedureDate: "2026-01-05" }),
    ];
    const { container } = render(<ProcedureList rows={rows} {...handlers} />);
    const dateHeader = screen.getByText("Date").closest("th") as Element;

    expect(dateHeader.querySelector(".lucide-arrow-up")).not.toBeNull();
    expect(container.querySelectorAll("thead svg.lucide-arrow-up")).toHaveLength(1);
    expect(patientNames()).toEqual(["Alice", "Bob"]);

    fireEvent.click(dateHeader);

    expect(dateHeader.querySelector(".lucide-arrow-down")).not.toBeNull();
    expect(patientNames()).toEqual(["Bob", "Alice"]);
  });

  test.each([
    ["Amount", { billedAmount: 2000 }, { billedAmount: 1000 }],
    ["Status", { status: "RECONCILIATED" }, { status: "CREATED" }],
  ] as const)(
    "PRO-170A, PRO-170F: the '%s' header sorts the rows and takes the arrow",
    (headerText, high, low) => {
      const rows = [
        makeProcedureRow({ rowId: "r-b", patientName: "Bob", ...high }),
        makeProcedureRow({ rowId: "r-a", patientName: "Alice", ...low }),
      ];
      const { container } = render(<ProcedureList rows={rows} {...handlers} />);
      const header = screen.getByText(headerText).closest("th") as Element;

      fireEvent.click(header);

      expect(patientNames()).toEqual(["Alice", "Bob"]);
      expect(header.querySelector(".lucide-arrow-up")).not.toBeNull();
      expect(container.querySelectorAll("thead svg.lucide-arrow-up")).toHaveLength(1);
    },
  );

  test("PRC-037: a payment reads its method and its date; the status tells the reconciliation's", () => {
    const row = makeProcedureRow({
      fundReconciliationDate: "2026-03-15",
      payment: { method: "FUND", date: "2026-04-01" },
      status: "FUND_PAID",
    });
    render(<ProcedureList rows={[row]} {...handlers} />);
    expect(screen.getByRole("cell", { name: /^Fund · .*2026/ })).toBeInTheDocument();
    expect(screen.getByText("Paid").closest("td")?.title).toMatch(/^Reconciled on .*2026/);
  });

  test("PRC-037: a status with no reconciliation tells nothing on hover", () => {
    render(<ProcedureList rows={[makeProcedureRow({ status: "CREATED" })]} {...handlers} />);
    expect(screen.getByText("Created").closest("td")?.title).toBe("");
  });

  test("PRC-037: the names that may be cut are read whole on hover", () => {
    const row = makeProcedureRow({
      patientName: "Alice",
      fundName: "CPAM",
      procedureName: "Visit",
    });
    render(<ProcedureList rows={[row]} {...handlers} />);
    for (const name of ["Alice", "CPAM", "Visit"]) {
      expect(screen.getByTitle(name)).toBeInTheDocument();
    }
  });

  test.each([
    ["FUND", "Fund"],
    ["CHECK", "Check"],
    ["BANK_CARD", "Card"],
    ["CASH", "Cash"],
    ["BANK_TRANSFER", "Transfer"],
  ] as const)("PRO-334 — a procedure read with %s says %s", (method, label) => {
    const row = makeProcedureRow({ payment: { method, date: null } });
    render(<ProcedureList rows={[row]} {...handlers} />);
    expect(screen.getByRole("cell", { name: label })).toBeInTheDocument();
  });

  test("overdue row (PRO-320) carries the warning class, data marker, and translated title", () => {
    const overdue = makeProcedureRow({
      rowId: "r-overdue",
      id: "p-overdue",
      patientName: "Old Act",
      status: "CREATED",
      isOverdue: true,
    });
    const normal = makeProcedureRow({
      rowId: "r-normal",
      id: "p-normal",
      patientName: "Recent Act",
      status: "CREATED",
      isOverdue: false,
    });
    const { container } = render(<ProcedureList rows={[overdue, normal]} {...handlers} />);

    const overdueRows = container.querySelectorAll('tbody tr[data-overdue="true"]');
    expect(overdueRows.length).toBe(1);
    const overdueTr = overdueRows[0];
    expect(overdueTr).toHaveAttribute("id", "procedure-row-p-overdue"); // F25 stable row id
    expect(overdueTr).toHaveClass("m3-tr-warning");
    expect(overdueTr).toHaveAttribute("title", "Overdue — should normally have been paid by now");
    // Screen-reader affordance: an sr-only span echoes the reason next to the badge.
    expect(overdueTr?.querySelector(".sr-only")?.textContent).toBe(
      "Overdue — should normally have been paid by now",
    );
    // Badge is unaffected — an overdue row still shows the CREATED status badge.
    expect(overdueTr?.textContent).toContain("Created");

    // The non-overdue row gets no marker, no warning tint, no title.
    const normalTr = Array.from(container.querySelectorAll("tbody tr")).find((tr) =>
      tr.textContent?.includes("Recent Act"),
    );
    expect(normalTr).not.toHaveClass("m3-tr-warning");
    expect(normalTr).not.toHaveAttribute("data-overdue");
    expect(normalTr).not.toHaveAttribute("title");
  });

  test("PRC-014: a double-click on a row opens it", () => {
    const onEdit = vi.fn();
    const row = makeProcedureRow({
      rowId: "r1",
      id: "proc-1",
      patientName: "Alice",
      status: "CREATED",
    });
    render(<ProcedureList rows={[row]} {...handlers} onEdit={onEdit} />);
    fireEvent.doubleClick(screen.getByText("Alice"));
    expect(onEdit).toHaveBeenCalledWith(row);
  });

  test("PRC-014: a double-click on the delete button does not open the row", () => {
    const onEdit = vi.fn();
    const row = makeProcedureRow({
      rowId: "r1",
      id: "proc-1",
      patientName: "Alice",
      status: "CREATED",
    });
    render(<ProcedureList rows={[row]} {...handlers} onEdit={onEdit} />);
    fireEvent.doubleClick(screen.getByRole("button", { name: "Delete procedure" }));
    expect(onEdit).not.toHaveBeenCalled();
  });

  test("#494: the unpaid list shows what is awaited and from whom, in place of the payment columns", () => {
    const rows = [
      makeProcedureRow({
        rowId: "r1",
        id: "r1",
        fundIdentifier: "931",
        awaitedAmount: 20,
        awaitedFrom: { kind: "Fund", fund_id: "f-931" },
      }),
      makeProcedureRow({
        rowId: "r2",
        id: "r2",
        awaitedAmount: 50,
        awaitedFrom: { kind: "Patient" },
      }),
      makeProcedureRow({
        id: "r3",
        rowId: "r3",
        awaitedFrom: { kind: "Patient" },
        procedure: makeProcedure({ expected_payment_method: "CHECK" }),
      }),
    ];

    render(<ProcedureList rows={rows} unpaid {...handlers} />);

    expect(screen.getByText("Still owed")).toBeInTheDocument();
    expect(screen.queryByText("Payment")).toBeNull();
    const cells = (id: string) =>
      Array.from(document.getElementById(id)?.querySelectorAll("td") ?? []).map(
        (td) => td.textContent,
      );
    expect(cells("procedure-row-r1")).toContain("Fund 931");
    expect(cells("procedure-row-r2")).toContain("Patient");
    expect(cells("procedure-row-r3")).toContain("Patient · Check");
  });

  test("#494: a read in flight says so rather than an empty list", () => {
    render(<ProcedureList rows={[]} unpaid isLoading {...handlers} />);

    expect(screen.getByText("Loading procedures...")).toBeInTheDocument();
    expect(screen.queryByText("No procedures for this period")).toBeNull();
  });

  describe("#597 — write-off", () => {
    test("PRO-340: an unpaid row with an amount awaited asks to be written off", async () => {
      const row = makeProcedureRow();
      render(<ProcedureList rows={[row]} {...handlers} />);
      expect(screen.queryByText("Written off")).not.toBeInTheDocument();
      await openMenu();
      await userEvent.click(entry("Write off"));
      expect(handlers.onWriteOff).toHaveBeenCalledWith(row, "write_off");
    });

    test("PRO-340A: a row the backend does not let write off cannot be", async () => {
      const row = makeProcedureRow({ actions: makeActions({ can_write_off: false }) });
      render(<ProcedureList rows={[row]} {...handlers} />);
      await openMenu();
      expect(entry("Write off")).toHaveAttribute("aria-disabled", "true");
      fireEvent.click(entry("Write off"));
      expect(handlers.onWriteOff).not.toHaveBeenCalled();
    });

    test("PRO-341: a written-off row asks to undo it", async () => {
      const row = makeProcedureRow({ writtenOffOn: "2026-12-12" });
      render(<ProcedureList rows={[row]} {...handlers} />);
      await openMenu();
      expect(screen.queryByRole("menuitem", { name: "Write off" })).not.toBeInTheDocument();
      await userEvent.click(entry("Undo write-off"));
      expect(handlers.onWriteOff).toHaveBeenCalledWith(row, "undo_write_off");
    });

    test.each([
      ["CREATED", ["Written off"]],
      ["PARTIALLY_FUND_PAID", ["Partially Fund Paid", "Written off"]],
    ])("a written-off %s row reads %j", (status, labels) => {
      const row = makeProcedureRow({ status, writtenOffOn: "2026-12-12" });
      render(<ProcedureList rows={[row]} {...handlers} />);
      for (const label of labels) expect(screen.getByText(label)).toBeInTheDocument();
      expect(screen.queryByText("Created")).not.toBeInTheDocument();
    });
  });
});
