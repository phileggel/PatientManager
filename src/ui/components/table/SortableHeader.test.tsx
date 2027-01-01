import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SortableHeader } from "./SortableHeader";

type Column = "name" | "amount";
type Sort = { key: Column; direction: "asc" | "desc" } | null;

describe("SortableHeader (#1213)", () => {
  const onSort = vi.fn();
  beforeEach(() => {
    onSort.mockClear();
  });

  const showTitles = (sort: Sort) =>
    render(
      <table>
        <thead>
          <tr>
            <SortableHeader id="sort-name" column="name" sort={sort} onSort={onSort}>
              Name
            </SortableHeader>
            <SortableHeader
              id="sort-amount"
              column="amount"
              sort={sort}
              onSort={onSort}
              align="end"
            >
              Amount
            </SortableHeader>
          </tr>
        </thead>
      </table>,
    );

  it.each(["{Enter}", " "])("is reached with Tab, and sorts once on %j", async (key) => {
    const user = userEvent.setup();
    showTitles(null);

    await user.tab();
    await user.tab();
    expect(screen.getByRole("button", { name: "Amount" })).toHaveFocus();
    await user.keyboard(key);

    expect(onSort.mock.calls).toEqual([["amount"]]);
  });

  it.each(["button", "columnheader"])("sorts once on a click on the %s", async (role) => {
    showTitles(null);

    await userEvent.click(screen.getByRole(role, { name: "Name" }));

    expect(onSort.mock.calls).toEqual([["name"]]);
  });

  it.each([
    [null, "none"],
    [{ key: "name", direction: "asc" }, "ascending"],
    [{ key: "name", direction: "desc" }, "descending"],
    [{ key: "amount", direction: "asc" }, "none"],
  ] as const)("says the order of the list: %j", (sort, expected) => {
    showTitles(sort);

    expect(screen.getByRole("columnheader", { name: "Name" })).toHaveAttribute(
      "aria-sort",
      expected,
    );
  });
});
