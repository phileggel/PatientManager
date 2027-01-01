import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { SegmentedControl } from "./SegmentedControl";

const options = [
  { value: "groups", label: "Paiements annoncés" },
  { value: "procedures", label: "Actes" },
] as const;

describe("SegmentedControl (#744)", () => {
  it("is a labelled group whose chosen segment is pressed", () => {
    render(
      <SegmentedControl
        id="demo-scope"
        label="Choisir parmi"
        options={options}
        value="groups"
        onChange={vi.fn()}
      />,
    );

    expect(screen.getByRole("group", { name: "Choisir parmi" })).toBeTruthy();
    expect(document.getElementById("demo-scope-groups")?.getAttribute("aria-pressed")).toBe("true");
    expect(document.getElementById("demo-scope-procedures")?.getAttribute("aria-pressed")).toBe(
      "false",
    );
  });

  it("gives the value of the segment clicked", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(
      <SegmentedControl
        id="demo-scope"
        label="Choisir parmi"
        options={options}
        value="groups"
        onChange={onChange}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Actes" }));
    expect(onChange).toHaveBeenCalledWith("procedures");
  });

  it("takes no click while disabled", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(
      <SegmentedControl
        id="demo-scope"
        label="Choisir parmi"
        options={options}
        value="groups"
        onChange={onChange}
        disabled
      />,
    );

    await user.click(screen.getByRole("button", { name: "Actes" }));
    expect(onChange).not.toHaveBeenCalled();
  });
});
