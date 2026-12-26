import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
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

const PATIENTS = [
  { id: "1", label: "Durand Hugo" },
  { id: "2", label: "Martin Lucie" },
];

function Form({ initial, isClearable }: { initial: string; isClearable?: boolean }) {
  const [value, setValue] = useState(initial);
  return (
    <>
      <ComboboxField
        id="patient"
        label="Patient"
        items={PATIENTS}
        displayKey="label"
        idKey="id"
        value={value}
        onChange={setValue}
        isClearable={isClearable}
      />
      <button type="button">Elsewhere</button>
      <output>{value || "none"}</output>
    </>
  );
}

describe("ComboboxField — what it shows is what is saved (#1153)", () => {
  const field = () => screen.getByLabelText("Patient");
  const leave = () => userEvent.click(screen.getByText("Elsewhere"));

  it("shows the value held again when a name is typed and none is picked", async () => {
    render(<Form initial="1" />);
    await userEvent.clear(field());
    await userEvent.type(field(), "Martin Lucie");
    await screen.findByRole("option", { name: "Martin Lucie" });

    await leave();

    await waitFor(() => expect(field()).toHaveValue("Durand Hugo"));
    expect(screen.getByRole("status")).toHaveTextContent("1");
  });

  it("is empty again when a name is typed, none is picked and it held nothing", async () => {
    render(<Form initial="" />);
    await userEvent.type(field(), "Martin");

    await leave();

    await waitFor(() => expect(field()).toHaveValue(""));
  });

  it("shows the value held again when it is emptied and cannot be cleared", async () => {
    render(<Form initial="1" />);
    await userEvent.clear(field());

    await leave();

    await waitFor(() => expect(field()).toHaveValue("Durand Hugo"));
    expect(screen.getByRole("status")).toHaveTextContent("1");
  });

  it("holds nothing once emptied, when it can be cleared", async () => {
    render(<Form initial="1" isClearable />);
    await userEvent.clear(field());

    await leave();

    expect(field()).toHaveValue("");
    expect(screen.getByRole("status")).toHaveTextContent("none");
  });

  it("holds the option picked", async () => {
    render(<Form initial="1" isClearable />);
    await userEvent.clear(field());
    await userEvent.type(field(), "Martin");
    await userEvent.click(await screen.findByRole("option", { name: "Martin Lucie" }));

    await leave();

    expect(field()).toHaveValue("Martin Lucie");
    expect(screen.getByRole("status")).toHaveTextContent("2");
  });
});
