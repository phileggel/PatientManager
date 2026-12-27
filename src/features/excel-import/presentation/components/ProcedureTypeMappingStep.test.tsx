import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as gateway from "../../api/gateway";
import { ProcedureTypeMappingStep } from "./ProcedureTypeMappingStep";

vi.mock("../../api/gateway");
vi.mock("./CreateProcedureTypeModal", () => ({ CreateProcedureTypeModal: () => null }));

const procedureMappings = [
  { procedure_type_tmp_id: "tmp-1", amount: 40000, proposed_type_id: "type-1" },
  { procedure_type_tmp_id: "tmp-2", amount: 55000, proposed_type_id: "import-pdf" },
];
const procedureTypes = [
  { id: "import-pdf", name: "Import", default_amount: 0, category: null },
  { id: "type-1", name: "Consultation", default_amount: 40000, category: null },
  { id: "type-2", name: "Visite", default_amount: 40000, category: null },
];

function renderStep(savedMappingsRead = true) {
  const onMappingComplete = vi.fn();
  render(
    <ProcedureTypeMappingStep
      procedureMappings={procedureMappings}
      savedMappingsRead={savedMappingsRead}
      procedureTypes={procedureTypes}
      onMappingComplete={onMappingComplete}
    />,
  );
  return onMappingComplete;
}

const typeOf = (amount: RegExp) => screen.getByRole("combobox", { name: amount });

describe("ProcedureTypeMappingStep", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("#387: each amount's type list is named after its amount", () => {
    renderStep();

    expect(typeOf(/^Procedure type for .*40/)).toHaveAttribute(
      "id",
      "excel-import-mapping-type-tmp-1",
    );
  });

  it("EXI-252: shows the proposed type of each amount", () => {
    renderStep();

    expect(typeOf(/^Procedure type for .*40/)).toHaveDisplayValue(/^Consultation/);
    expect(typeOf(/^Procedure type for .*55/)).toHaveDisplayValue(/^Import \(/);
  });

  it("offers the procedure types and a new one, nothing else", () => {
    renderStep();

    const offered = within(typeOf(/^Procedure type for .*40/)).getAllByRole("option");

    expect(offered.map((option) => option.textContent?.replace(/ \(.*/, ""))).toEqual([
      "Import",
      "Consultation",
      "Visite",
      "+ Create new type...",
    ]);
  });

  it("sends and saves the types shown: the one chosen, and the proposed one left alone", async () => {
    const onMappingComplete = renderStep();

    await userEvent.selectOptions(typeOf(/^Procedure type for .*40/), "type-2");
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));

    expect(onMappingComplete).toHaveBeenCalledWith({ "tmp-1": "type-2", "tmp-2": "import-pdf" });
    expect(gateway.saveExcelAmountMappings).toHaveBeenCalledWith([
      { amount: 40000, procedure_type_id: "type-2" },
      { amount: 55000, procedure_type_id: "import-pdf" },
    ]);
  });

  it("EXI-S11, EXI-231: saves nothing when the saved mappings could not be read", async () => {
    const onMappingComplete = renderStep(false);

    await userEvent.selectOptions(typeOf(/^Procedure type for .*40/), "type-2");
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));

    expect(onMappingComplete).toHaveBeenCalledWith({ "tmp-1": "type-2", "tmp-2": "import-pdf" });
    expect(gateway.saveExcelAmountMappings).not.toHaveBeenCalled();
  });
});
