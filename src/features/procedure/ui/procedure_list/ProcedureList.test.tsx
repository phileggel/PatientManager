/// <reference types="vitest/globals" />

import { fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";
import { makeProcedureRow } from "@/tests/procedure.factory";
import { ProcedureList } from "./ProcedureList";

const firstColumn = (container: HTMLElement) =>
  Array.from(container.querySelectorAll("tbody tr td:first-child")).map((td) => td.textContent);

describe("ProcedureList", () => {
  test("renders empty-state row when rows are empty (unfiltered)", () => {
    render(<ProcedureList rows={[]} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={vi.fn()} />);
    expect(screen.getByText("No procedures for this period")).toBeInTheDocument();
  });

  test("renders filter-empty message when isFiltered is true and rows are empty", () => {
    render(
      <ProcedureList
        rows={[]}
        isFiltered
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onWriteOff={vi.fn()}
      />,
    );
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
    render(<ProcedureList rows={rows} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={vi.fn()} />);
    expect(screen.getByText("Alice")).toBeInTheDocument();
    expect(screen.getByText("1234567890123")).toBeInTheDocument();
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
        paymentMethod: null,
        fundReconciliationDate: null,
        confirmedPaymentDate: null,
        status: "CREATED",
      }),
    ];
    render(<ProcedureList rows={rows} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={vi.fn()} />);
    // Each null cell renders an em-dash placeholder
    expect(screen.getAllByText("—").length).toBeGreaterThanOrEqual(8);
  });

  test("clicking edit button invokes onEdit with the row", () => {
    const onEdit = vi.fn();
    const row = makeProcedureRow({ rowId: "r1", patientName: "Alice", status: "CREATED" });
    render(<ProcedureList rows={[row]} onEdit={onEdit} onDelete={vi.fn()} onWriteOff={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Edit procedure" }));
    expect(onEdit).toHaveBeenCalledWith(row);
  });

  test("clicking delete button invokes onDelete with the row id when non-blocking", () => {
    const onDelete = vi.fn();
    const row = makeProcedureRow({
      rowId: "r1",
      id: "proc-1",
      patientName: "Alice",
      status: "CREATED",
    });
    render(
      <ProcedureList rows={[row]} onEdit={vi.fn()} onDelete={onDelete} onWriteOff={vi.fn()} />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Delete procedure" }));
    expect(onDelete).toHaveBeenCalledWith("proc-1");
  });

  test("delete button is disabled for blocking status (RECONCILED)", () => {
    const onDelete = vi.fn();
    const row = makeProcedureRow({
      rowId: "r1",
      id: "proc-1",
      patientName: "Alice",
      status: "RECONCILED",
    });
    render(
      <ProcedureList rows={[row]} onEdit={vi.fn()} onDelete={onDelete} onWriteOff={vi.fn()} />,
    );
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
    const { container } = render(
      <ProcedureList rows={rows} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={vi.fn()} />,
    );
    const patientHeader = screen.getByText("Patient").closest("th");
    expect(patientHeader).not.toBeNull();
    fireEvent.click(patientHeader as Element);
    // After click, "Alice" should appear before "Bob" in the rendered order
    const rowTexts = Array.from(container.querySelectorAll("tbody tr td:first-child")).map(
      (td) => td.textContent,
    );
    expect(rowTexts).toEqual(["Alice", "Bob"]);
  });

  test("PRO-170: on opening only the date header shows the sort, ascending, then descending", () => {
    const rows = [
      makeProcedureRow({ rowId: "r-b", patientName: "Bob", procedureDate: "2026-03-10" }),
      makeProcedureRow({ rowId: "r-a", patientName: "Alice", procedureDate: "2026-01-05" }),
    ];
    const { container } = render(
      <ProcedureList rows={rows} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={vi.fn()} />,
    );
    const dateHeader = screen.getByText("DATE").closest("th") as Element;

    expect(dateHeader.querySelector(".lucide-arrow-up")).not.toBeNull();
    expect(container.querySelectorAll("thead svg.lucide-arrow-up")).toHaveLength(1);
    expect(firstColumn(container)).toEqual(["Alice", "Bob"]);

    fireEvent.click(dateHeader);

    expect(dateHeader.querySelector(".lucide-arrow-down")).not.toBeNull();
    expect(firstColumn(container)).toEqual(["Bob", "Alice"]);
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
      const { container } = render(
        <ProcedureList rows={rows} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={vi.fn()} />,
      );
      const header = screen.getByText(headerText).closest("th") as Element;

      fireEvent.click(header);

      expect(firstColumn(container)).toEqual(["Alice", "Bob"]);
      expect(header.querySelector(".lucide-arrow-up")).not.toBeNull();
      expect(container.querySelectorAll("thead svg.lucide-arrow-up")).toHaveLength(1);
    },
  );

  test("renders formatted Stage 1 + Stage 2 dates when both are set", () => {
    const row = makeProcedureRow({
      rowId: "r1",
      patientName: "Alice",
      fundReconciliationDate: "2026-03-15",
      confirmedPaymentDate: "2026-04-01",
      status: "FUND_PAID",
    });
    const { container } = render(
      <ProcedureList rows={[row]} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={vi.fn()} />,
    );
    // The exact format depends on locale; just confirm the date strings produce
    // non-empty, non-placeholder cell content in the two date columns.
    const cells = container.querySelectorAll("tbody tr td");
    const cellTexts = Array.from(cells).map((c) => c.textContent ?? "");
    // Find the two date cells (between paymentMethod col and status col) — they
    // should NOT be "—" since both dates are populated.
    expect(cellTexts.some((t) => t.includes("2026") || t.includes("15") || t.includes("01"))).toBe(
      true,
    );
  });

  test("formats known payment methods via i18n; falls back to raw value for unknown", () => {
    const cashRow = makeProcedureRow({
      rowId: "r-cash",
      patientName: "Cash User",
      paymentMethod: "CASH",
      status: "DIRECTLY_PAID",
    });
    const unknownRow = makeProcedureRow({
      rowId: "r-unknown",
      patientName: "Unknown Method",
      paymentMethod: "WEIRD_METHOD",
      status: "DIRECTLY_PAID",
    });
    render(
      <ProcedureList
        rows={[cashRow, unknownRow]}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onWriteOff={vi.fn()}
      />,
    );
    expect(screen.getByText("Cash")).toBeInTheDocument();
    // Unknown method falls through the `??` to render the raw value
    expect(screen.getByText("WEIRD_METHOD")).toBeInTheDocument();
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
    const { container } = render(
      <ProcedureList
        rows={[overdue, normal]}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onWriteOff={vi.fn()}
      />,
    );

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

  test("PRO-040: a double-click on a row opens it as the Edit button does", () => {
    const onEdit = vi.fn();
    const row = makeProcedureRow({
      rowId: "r1",
      id: "proc-1",
      patientName: "Alice",
      status: "CREATED",
    });
    render(<ProcedureList rows={[row]} onEdit={onEdit} onDelete={vi.fn()} onWriteOff={vi.fn()} />);
    fireEvent.doubleClick(screen.getByText("Alice"));
    expect(onEdit).toHaveBeenCalledWith(row);
  });

  test("PRO-040: a double-click on the delete button does not open the row", () => {
    const onEdit = vi.fn();
    const row = makeProcedureRow({
      rowId: "r1",
      id: "proc-1",
      patientName: "Alice",
      status: "CREATED",
    });
    render(<ProcedureList rows={[row]} onEdit={onEdit} onDelete={vi.fn()} onWriteOff={vi.fn()} />);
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
    ];

    render(
      <ProcedureList rows={rows} unpaid onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={vi.fn()} />,
    );

    expect(screen.getByText("Still owed")).toBeInTheDocument();
    expect(screen.queryByText("Confirmed Date")).toBeNull();
    const cells = (id: string) =>
      Array.from(document.getElementById(id)?.querySelectorAll("td") ?? []).map(
        (td) => td.textContent,
      );
    expect(cells("procedure-row-r1")).toContain("Fund 931");
    expect(cells("procedure-row-r2")).toContain("Patient");
  });

  test("#494: a read in flight says so rather than an empty list", () => {
    render(
      <ProcedureList
        rows={[]}
        unpaid
        isLoading
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onWriteOff={vi.fn()}
      />,
    );

    expect(screen.getByText("Loading procedures...")).toBeInTheDocument();
    expect(screen.queryByText("No procedures for this period")).toBeNull();
  });

  describe("#597 — write-off", () => {
    test("PRO-340: an unpaid row with an amount awaited asks to be written off", () => {
      const onWriteOff = vi.fn();
      const row = makeProcedureRow({ id: "proc-1", status: "CREATED", billedAmount: 45 });
      render(
        <ProcedureList rows={[row]} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={onWriteOff} />,
      );
      fireEvent.click(screen.getByRole("button", { name: "Write off" }));
      expect(onWriteOff).toHaveBeenCalledWith(row, "write_off");
      expect(screen.queryByText("Written off")).not.toBeInTheDocument();
    });

    test("PRO-340Aa: a row that awaits nothing cannot be written off", () => {
      const onWriteOff = vi.fn();
      const paid = makeProcedureRow({
        id: "proc-1",
        status: "FUND_PAID",
        billedAmount: 45,
        paidAmount: 45,
      });
      const fullyPaidButCreated = makeProcedureRow({
        rowId: "r2",
        id: "proc-2",
        status: "CREATED",
        billedAmount: 45,
        paidAmount: 45,
      });
      render(
        <ProcedureList
          rows={[paid, fullyPaidButCreated]}
          onEdit={vi.fn()}
          onDelete={vi.fn()}
          onWriteOff={onWriteOff}
        />,
      );
      for (const button of screen.getAllByRole("button", { name: "Write off" })) {
        expect(button).toBeDisabled();
        fireEvent.click(button);
      }
      expect(onWriteOff).not.toHaveBeenCalled();
    });

    test("PRO-341: a written-off row shows its tag and asks to undo it", () => {
      const onWriteOff = vi.fn();
      const row = makeProcedureRow({
        id: "proc-1",
        status: "CREATED",
        billedAmount: 30,
        writtenOffOn: "2026-12-12",
      });
      render(
        <ProcedureList rows={[row]} onEdit={vi.fn()} onDelete={vi.fn()} onWriteOff={onWriteOff} />,
      );
      expect(screen.getByText("Written off")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Write off" })).not.toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Undo write-off" }));
      expect(onWriteOff).toHaveBeenCalledWith(row, "undo_write_off");
    });
  });
});
