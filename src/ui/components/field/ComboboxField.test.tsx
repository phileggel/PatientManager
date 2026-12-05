import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ModalContainer } from "../modal/ModalContainer";
import { ComboboxField } from "./ComboboxField";

const ITEMS = [{ id: "1", label: "Martin Claire" }];
const noResult = (q: string) => `No patient matches ${q}`;

function renderField(onCreateNew?: (q: string) => void) {
  render(
    <ComboboxField
      id="patient"
      label="Patient"
      items={ITEMS}
      displayKey="label"
      idKey="id"
      value=""
      onChange={vi.fn()}
      onCreateNew={onCreateNew}
      createLabel="Create the patient"
      noResultLabel={noResult}
    />,
  );
}

describe("ComboboxField", () => {
  it("PRO-150, PRO-160: in creation mode a search with no result shows the message and the create action", async () => {
    renderField(vi.fn());
    await userEvent.type(screen.getByLabelText("Patient"), "zzz");
    expect(await screen.findByText("No patient matches zzz")).toBeInTheDocument();
    expect(screen.getByText("Create the patient")).toBeInTheDocument();
  });

  it("PRO-160: in edit mode a search with no result shows the message alone", async () => {
    renderField();
    await userEvent.type(screen.getByLabelText("Patient"), "zzz");
    expect(await screen.findByText("No patient matches zzz")).toBeInTheDocument();
    expect(screen.queryByText("Create the patient")).not.toBeInTheDocument();
  });
});

describe("ComboboxField — hidden label (#697)", () => {
  it("keeps the label for screen readers only", () => {
    render(
      <ComboboxField
        id="fund"
        label="Caisse"
        items={ITEMS}
        displayKey="label"
        idKey="id"
        value=""
        onChange={vi.fn()}
        hideLabel
      />,
    );

    const field = screen.getByLabelText("Caisse");
    expect(field).toBeInTheDocument();
    expect(document.querySelector('label[for="fund"]')?.className).toContain("sr-only");
  });
});

describe("ComboboxField — in a modal (#807)", () => {
  it("#807 — lists its options inside the open dialog, where a click picks one", async () => {
    const onChange = vi.fn();
    render(
      <ModalContainer id="fund-modal" isOpen onClose={vi.fn()}>
        <ComboboxField
          id="fund"
          label="Caisse"
          items={[{ id: "f-1", fund_identifier: "301", name: "CPAM n°301" }]}
          displayKey="name"
          idKey="id"
          searchKeys={["fund_identifier", "name"]}
          value=""
          onChange={onChange}
        />
      </ModalContainer>,
    );

    await userEvent.type(screen.getByLabelText("Caisse"), "301");
    const option = await screen.findByRole("option", { name: "CPAM n°301" });

    // Portaled to the page body, the list sits under the dialog's top layer.
    expect(option.closest("dialog")?.id).toBe("fund-modal");
    await userEvent.click(option);
    expect(onChange).toHaveBeenCalledWith("f-1");
  });
});
