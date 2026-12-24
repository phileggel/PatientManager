/// <reference types="vitest/globals" />

import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { vi } from "vitest";
import { AmountField } from "./AmountField";

const onChange = vi.fn();

function Form({ recorded = null }: { recorded?: number | null }) {
  const [amount, setAmount] = useState(recorded);
  return (
    <AmountField
      id="test-amount"
      label="Amount"
      value={amount}
      onChange={(value) => {
        onChange(value);
        setAmount(value);
      }}
    />
  );
}

describe("AmountField", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  test.each([
    ["42,505", "42,51", 42.51],
    ["42.505", "42,51", 42.51],
    ["-42,505", "-42,51", -42.51],
    ["1 234,5", "1 234,50", 1234.5],
    [",5", "0,50", 0.5],
    ["12,", "12,00", 12],
  ])(
    "NUM-010 to NUM-012: typed %s, it shows %s once left and hands over the same",
    async (typed, shown, sent) => {
      render(<Form />);

      await userEvent.type(screen.getByLabelText("Amount"), typed);
      await userEvent.tab();

      const field = screen.getByLabelText<HTMLInputElement>("Amount");
      expect(field.value.replace(/\s/g, " ")).toBe(shown);
      expect(onChange).toHaveBeenLastCalledWith(sent);
    },
  );

  test.each(["12abc", "abc", "1.234,50", "-"])(
    "%s is no amount, and its text stays",
    async (typed) => {
      render(<Form recorded={42.51} />);

      await userEvent.clear(screen.getByLabelText("Amount"));
      await userEvent.type(screen.getByLabelText("Amount"), typed);
      await userEvent.tab();

      expect(onChange).toHaveBeenLastCalledWith(null);
      expect(screen.getByLabelText("Amount")).toHaveValue(typed.replace(".", ","));
    },
  );

  test("the text stays as typed until the field is left", async () => {
    render(<Form />);

    await userEvent.type(screen.getByLabelText("Amount"), "42,505");

    expect(screen.getByLabelText("Amount")).toHaveValue("42,505");
  });

  test("an amount already recorded is not changed by passing through the field", async () => {
    render(<Form recorded={42.505} />);

    await userEvent.click(screen.getByLabelText("Amount"));
    await userEvent.tab();

    expect(onChange).not.toHaveBeenCalled();
  });

  test.each(["{Enter}", " "])("the clear button answers the key '%s' (#1063)", async (key) => {
    render(<Form recorded={42.5} />);
    await userEvent.tab();
    await userEvent.tab();
    expect(screen.getByRole("button", { name: "Clear" })).toHaveFocus();

    await userEvent.keyboard(key);

    expect(screen.getByLabelText("Amount")).toHaveValue("");
    expect(onChange).toHaveBeenLastCalledWith(null);
    // The button is gone: the focus goes to the field, not out of the window.
    expect(screen.getByLabelText("Amount")).toHaveFocus();
  });

  test("the clear button clicked leaves the focus in the field", async () => {
    render(<Form recorded={42.5} />);
    await userEvent.click(screen.getByLabelText("Amount"));

    await userEvent.click(screen.getByRole("button", { name: "Clear" }));

    expect(screen.getByLabelText("Amount")).toHaveValue("");
    expect(screen.getByLabelText("Amount")).toHaveFocus();
  });
});
