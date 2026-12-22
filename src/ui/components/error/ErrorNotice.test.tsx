import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ErrorNotice } from "./ErrorNotice";
import { reportProblem } from "./reportProblem";

describe("ErrorNotice (#349)", () => {
  it.each(["page", "box", "text"] as const)(
    "%s: says the error and opens the report",
    async (variant) => {
      const opened = vi.fn();
      const unsubscribe = reportProblem.subscribe(opened);
      render(
        <ErrorNotice id="save-error" variant={variant}>
          Not saved.
        </ErrorNotice>,
      );

      expect(screen.getByRole("alert")).toHaveTextContent("Not saved.");
      await userEvent.click(screen.getByRole("button", { name: "Report" }));

      expect(opened).toHaveBeenCalledTimes(1);
      unsubscribe();
    },
  );

  it("shows a title, and its own buttons before the report's", () => {
    render(
      <ErrorNotice
        id="import-error"
        title="Import failed"
        actions={<button type="button">Retry</button>}
      >
        Unreadable file.
      </ErrorNotice>,
    );

    expect(screen.getByRole("alert")).toHaveTextContent("Import failed");
    expect(screen.getAllByRole("button").map((button) => button.textContent)).toEqual([
      "Retry",
      "Report",
    ]);
  });

  it("does not send the form it is in", async () => {
    const onSubmit = vi.fn((event: React.FormEvent) => event.preventDefault());
    render(
      <form onSubmit={onSubmit}>
        <ErrorNotice id="form-error">Refused.</ErrorNotice>
      </form>,
    );

    await userEvent.click(screen.getByRole("button", { name: "Report" }));

    expect(onSubmit).not.toHaveBeenCalled();
  });
});
