import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DateField } from "./DateField";

const onChange = vi.fn();

function Form() {
  const [date, setDate] = useState("2026-05-01");
  return (
    <DateField
      id="test-date"
      label="Date"
      value={date}
      onChange={(e) => {
        onChange(e.target.value);
        setDate(e.target.value);
      }}
    />
  );
}

describe("DateField — the clear button (#1063)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it.each(["{Enter}", " "])("answers the key '%s'", async (key) => {
    render(<Form />);
    await userEvent.tab();
    await userEvent.tab();
    expect(screen.getByRole("button", { name: "Clear" })).toHaveFocus();

    await userEvent.keyboard(key);

    expect(screen.getByLabelText("Date")).toHaveValue("");
    expect(onChange).toHaveBeenLastCalledWith("");
    // The button is gone: the focus goes to the field, not out of the window.
    expect(screen.getByLabelText("Date")).toHaveFocus();
    expect(screen.queryByRole("dialog", { hidden: true })).not.toBeInTheDocument();
  });

  it("clicked, leaves the focus in the field and closes the calendar", async () => {
    render(<Form />);
    await userEvent.click(screen.getByLabelText("Date"));
    expect(screen.getByRole("dialog", { hidden: true })).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Clear" }));

    expect(screen.getByLabelText("Date")).toHaveValue("");
    expect(screen.getByLabelText("Date")).toHaveFocus();
    expect(screen.queryByRole("dialog", { hidden: true })).not.toBeInTheDocument();
  });
});

describe("DateField — the keyboard (#1155)", () => {
  it("goes from an empty field to the next one, not into the calendar", async () => {
    render(
      <>
        <DateField id="empty-date" label="Date" value="" onChange={onChange} />
        <DateField id="next-date" label="Next" value="" onChange={onChange} />
      </>,
    );
    await userEvent.click(screen.getByLabelText("Date"));
    expect(screen.getByRole("dialog", { hidden: true })).toBeInTheDocument();

    await userEvent.tab();

    expect(screen.getByLabelText("Next")).toHaveFocus();
  });
});

// A window opens with the focus in its first field (#1239): a date is not to cover the rest.
describe("DateField — what opens the calendar (#1239, #1240)", () => {
  const calendar = () => screen.queryByRole("dialog", { hidden: true });

  it("stays closed when the keyboard reaches the field, and opens with the down arrow", async () => {
    render(<Form />);
    await userEvent.tab();
    expect(screen.getByLabelText("Date")).toHaveFocus();
    expect(calendar()).not.toBeInTheDocument();

    await userEvent.keyboard("{ArrowDown}");

    expect(calendar()).toBeInTheDocument();
  });

  it("opens on a click in the field that has the focus already", async () => {
    render(<Form />);
    await userEvent.tab();

    await userEvent.click(screen.getByLabelText("Date"));

    expect(calendar()).toBeInTheDocument();
  });
});

describe("DateField — the calendar (#1155)", () => {
  it.each([
    ["previous", "2024-02-15"],
    ["next", "2024-04-15"],
  ])("the %s arrow then a day set the date", async (arrow, expected) => {
    render(<DateField id="any-date" label="Date" value="2024-03-10" onChange={onChange} />);
    await userEvent.click(screen.getByLabelText("Date"));

    await userEvent.click(document.getElementById(`any-date-${arrow}-month`) as HTMLElement);
    await userEvent.click(document.getElementById("any-date-day-15") as HTMLElement);

    expect(onChange).toHaveBeenCalledWith(
      expect.objectContaining({ target: expect.objectContaining({ value: expected }) }),
    );
  });
});
