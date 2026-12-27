import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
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

describe("DateField — the month as a French calendar (#1240)", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  /** The calendar's cells in reading order: seven headings, then the days, "" before the first. */
  const cells = (id: string) => {
    const texts = (grid: string) =>
      Array.from(document.getElementById(grid)?.children ?? [], (cell) => cell.textContent);
    return { headings: texts(`${id}-weekdays`), days: texts(`${id}-days`) };
  };
  const open = async (value: string) => {
    render(<DateField id="any-date" label="Date" value={value} onChange={onChange} />);
    await userEvent.click(screen.getByLabelText("Date"));
    return cells("any-date");
  };

  it.each([
    ["a month that starts on a Sunday", "2026-11-12", 6],
    ["a month that starts on a Monday", "2026-06-12", 0],
    ["a month that starts on a Tuesday", "2026-12-14", 1],
  ])("starts the week on Monday, in %s", async (_month, value, before) => {
    const { headings, days } = await open(value);

    expect(headings).toEqual(["L", "M", "M", "J", "V", "S", "D"]);
    expect(days.indexOf("1")).toBe(before);
  });

  it("marks the chosen day, told apart from today", async () => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 28, 9) });
    await open("2026-12-14");

    const day = (n: number) => document.getElementById(`any-date-day-${n}`);
    expect(day(14)).toHaveAttribute("aria-pressed", "true");
    expect(day(28)).toHaveAttribute("aria-pressed", "false");
    expect(day(28)).toHaveAttribute("aria-current", "date");
    expect(day(14)).not.toHaveAttribute("aria-current");
    expect(day(14)?.className).not.toBe(day(28)?.className);
  });

  it("marks no day in another month than the chosen one's", async () => {
    await open("2026-12-14");
    await userEvent.click(document.getElementById("any-date-next-month") as HTMLElement);

    expect(document.querySelectorAll('[aria-pressed="true"]')).toHaveLength(0);
  });

  it("ends above the field when there is no room below, however many weeks it holds", async () => {
    vi.spyOn(HTMLInputElement.prototype, "getBoundingClientRect").mockReturnValue({
      top: 500,
      bottom: 540,
      left: 20,
    } as DOMRect);
    vi.stubGlobal("innerHeight", 768);
    await open("2026-11-12");

    const calendar = screen.getByRole("dialog", { hidden: true });
    expect(calendar).toHaveStyle({ top: "auto", bottom: "272px" });
  });

  it("closes on Escape, alone: the window behind keeps what was typed", async () => {
    const onEscape = vi.fn();
    render(
      // biome-ignore lint/a11y/noStaticElementInteractions: stands for the window behind
      <div onKeyDown={onEscape}>
        <DateField id="any-date" label="Date" value="2026-12-14" onChange={onChange} />
      </div>,
    );
    await userEvent.click(screen.getByLabelText("Date"));

    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { hidden: true })).not.toBeInTheDocument();
    expect(onEscape).not.toHaveBeenCalled();

    await userEvent.keyboard("{Escape}");
    expect(onEscape).toHaveBeenCalledTimes(1);
  });

  it("stays open when it is asked for again just after a day was chosen", async () => {
    await open("2026-12-14");
    await userEvent.click(document.getElementById("any-date-day-15") as HTMLElement);
    await userEvent.click(screen.getByLabelText("Date"));

    // Longer than the delay after which leaving the field closes the calendar.
    await new Promise((resolve) => setTimeout(resolve, 300));
    expect(screen.getByRole("dialog", { hidden: true })).toBeInTheDocument();
  });
});
