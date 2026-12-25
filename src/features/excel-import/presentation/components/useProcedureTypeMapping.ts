import { useState } from "react";
import type { AmountToMap, ProcedureType } from "@/bindings";
import { saveExcelAmountMappings } from "../../api/gateway";

/** The value of the list's entry that opens the creation of a type. */
export const CREATE_NEW_TYPE = "create-new";

interface ProcedureTypeMappingInput {
  procedureMappings: AmountToMap[];
  savedMappingsRead: boolean;
  procedureTypes: ProcedureType[];
  onMappingComplete: (mapping: Record<string, string>) => void;
}

/** The type of each amount: the one the backend proposes (EXI-252), until the user chooses. */
export function useProcedureTypeMapping({
  procedureMappings,
  savedMappingsRead,
  procedureTypes,
  onMappingComplete,
}: ProcedureTypeMappingInput) {
  const [chosenTypes, setChosenTypes] = useState<Record<string, string>>({});
  // The amount a new type is being created for.
  const [newTypeFor, setNewTypeFor] = useState<AmountToMap | null>(null);
  // Shown at once; the list the page gives holds them once it is read again.
  const [createdTypes, setCreatedTypes] = useState<ProcedureType[]>([]);
  const availableTypes = [
    ...procedureTypes,
    ...createdTypes.filter((created) => !procedureTypes.some((type) => type.id === created.id)),
  ];

  const typeOf = (row: AmountToMap) =>
    chosenTypes[row.procedure_type_tmp_id] ?? row.proposed_type_id;

  const choose = (row: AmountToMap, typeId: string) =>
    setChosenTypes((prev) => ({ ...prev, [row.procedure_type_tmp_id]: typeId }));

  const chooseType = (row: AmountToMap, typeId: string) => {
    if (typeId === CREATE_NEW_TYPE) {
      setNewTypeFor(row);
    } else {
      choose(row, typeId);
    }
  };

  const handleTypeCreated = (newType: ProcedureType) => {
    setCreatedTypes((prev) => [...prev, newType]);
    if (newTypeFor !== null) {
      choose(newTypeFor, newType.id);
    }
    setNewTypeFor(null);
  };

  const handleConfirm = () => {
    // Saved for the next imports without waiting, unless the saved ones could not be read:
    // these stay as they are (EXI-231).
    if (savedMappingsRead) {
      saveExcelAmountMappings(
        procedureMappings.map((row) => ({ amount: row.amount, procedure_type_id: typeOf(row) })),
      );
    }
    onMappingComplete(
      Object.fromEntries(procedureMappings.map((row) => [row.procedure_type_tmp_id, typeOf(row)])),
    );
  };

  return {
    availableTypes,
    typeOf,
    newTypeAmount: newTypeFor?.amount ?? null,
    chooseType,
    closeNewType: () => setNewTypeFor(null),
    handleTypeCreated,
    handleConfirm,
  };
}
