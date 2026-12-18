import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { PdfGroupsNotice } from "./PdfGroupsNotice";

afterEach(() => vi.restoreAllMocks());

describe("PdfGroupsNotice", () => {
  it("lists two payments alike in fund, date and total twice, with no duplicate key", () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const group = { fund_label: "CPAM 931", payment_date: "2026-04-05", total_amount: -12_000 };

    render(
      <PdfGroupsNotice id="left-out" title="Title" body="Body" groups={[group, { ...group }]} />,
    );

    expect(screen.getAllByRole("listitem")).toHaveLength(2);
    expect(consoleError.mock.calls.flat().join(" ")).not.toMatch(/same key/);
  });

  it("FPA-S9: names each payment by its fund, payment date and total", () => {
    render(
      <PdfGroupsNotice
        id="imported"
        title="Title"
        body="Body"
        groups={[{ fund_label: "CPAM 931", payment_date: "2026-04-05", total_amount: 412_300 }]}
      />,
    );

    const item = screen.getByRole("listitem");
    expect(item).toHaveTextContent(/^CPAM 931 · 05\/04\/2026 · /);
    expect(item).toHaveTextContent(/412[.,]30/);
  });
});
