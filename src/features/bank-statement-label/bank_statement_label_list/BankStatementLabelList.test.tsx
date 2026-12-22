import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { BankStatementLabelList } from "./BankStatementLabelList";

const list = (state: { loading: boolean; loadFailed: boolean }) => (
  <BankStatementLabelList searchTerm="" rows={[]} reassign={vi.fn()} remove={vi.fn()} {...state} />
);

it("offers the report on a failed load only (#349)", () => {
  const { rerender } = render(list({ loading: false, loadFailed: false }));
  expect(screen.queryByRole("button", { name: "Report" })).toBeNull();

  rerender(list({ loading: false, loadFailed: true }));
  expect(screen.getByRole("alert")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Report" })).toBeInTheDocument();
});
