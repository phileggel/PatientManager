/// <reference types="vitest/globals" />

import { render, screen } from "@testing-library/react";
import { PeriodSelector } from "./PeriodSelector";

const MONTHS = [
  "january",
  "february",
  "march",
  "april",
  "may",
  "june",
  "july",
  "august",
  "september",
  "october",
  "november",
  "december",
];

describe("PeriodSelector", () => {
  it("offers the month and the year, each named for a screen reader", () => {
    render(
      <PeriodSelector
        selectedMonth={11}
        selectedYear={2026}
        yearRange={{ min: 2024, max: 2026 }}
        onMonthChange={() => {}}
        onYearChange={() => {}}
      />,
    );

    expect(screen.getAllByRole("combobox").map((field) => field.id)).toEqual([
      "month-selector",
      "year-selector",
    ]);
    expect(screen.getByLabelText("Month").id).toBe("month-selector");
    expect(screen.getByLabelText("Year").id).toBe("year-selector");
  });

  it("names the twelve months", () => {
    render(
      <PeriodSelector
        selectedMonth={11}
        selectedYear={2026}
        yearRange={{ min: 2026, max: 2026 }}
        onMonthChange={() => {}}
        onYearChange={() => {}}
      />,
    );

    const months = Array.from(screen.getByLabelText<HTMLSelectElement>(/Month/).options);
    expect(months.map((option) => option.text.toLowerCase())).toEqual(MONTHS);
  });
});
