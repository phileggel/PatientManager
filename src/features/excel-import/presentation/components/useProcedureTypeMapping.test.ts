import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { CREATE_NEW_TYPE, useProcedureTypeMapping } from "./useProcedureTypeMapping";

vi.mock("../../api/gateway");

const known = { procedure_type_tmp_id: "tmp-1", amount: 40000, proposed_type_id: "type-1" };
const unknown = { procedure_type_tmp_id: "tmp-2", amount: 55000, proposed_type_id: "import-pdf" };
const procedureTypes = [
  { id: "import-pdf", name: "Import", default_amount: 0, category: null },
  { id: "type-1", name: "Consultation", default_amount: 40000, category: null },
];
const created = { id: "type-new", name: "Bilan", default_amount: 55000, category: null };

function renderMapping() {
  const onMappingComplete = vi.fn();
  const input = {
    procedureMappings: [known, unknown],
    savedMappingsRead: true,
    procedureTypes,
    onMappingComplete,
  };
  const { result, rerender } = renderHook((props) => useProcedureTypeMapping(props), {
    initialProps: input,
  });
  return { result, onMappingComplete, input, rerender };
}

describe("useProcedureTypeMapping", () => {
  it("gives a type created from an amount's list to that amount alone", () => {
    const { result, onMappingComplete } = renderMapping();

    act(() => result.current.chooseType(unknown, CREATE_NEW_TYPE));
    expect(result.current.newTypeAmount).toBe(55000);
    act(() => result.current.handleTypeCreated(created));

    expect(result.current.newTypeAmount).toBeNull();
    expect(result.current.availableTypes).toContainEqual(created);
    act(() => result.current.handleConfirm());
    expect(onMappingComplete).toHaveBeenCalledWith({ "tmp-1": "type-1", "tmp-2": "type-new" });
  });

  it("lists a created type once when the page's list comes to hold it", () => {
    const { result, input, rerender } = renderMapping();
    act(() => result.current.chooseType(unknown, CREATE_NEW_TYPE));
    act(() => result.current.handleTypeCreated(created));

    rerender({ ...input, procedureTypes: [...procedureTypes, created] });

    expect(result.current.availableTypes).toEqual([...procedureTypes, created]);
  });

  it("keeps the proposed type when the creation is given up", () => {
    const { result } = renderMapping();

    act(() => result.current.chooseType(unknown, CREATE_NEW_TYPE));
    act(() => result.current.closeNewType());

    expect(result.current.newTypeAmount).toBeNull();
    expect(result.current.typeOf(unknown)).toBe("import-pdf");
  });
});
