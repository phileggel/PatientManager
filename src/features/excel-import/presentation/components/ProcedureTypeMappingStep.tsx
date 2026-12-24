/**
 * ProcedureTypeMappingStep - Maps each unique amount from the parsed Excel to a procedure type.
 *
 * The proposed type of each amount comes from the backend (EXI-252). The user's choices are
 * saved on confirm (fire-and-forget), before onMappingComplete is called.
 */

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AmountToMap, ProcedureType } from "@/bindings";
import { Button } from "@/ui/components/button";
import { toEuros } from "@/ui/format/amount";
import { useFormatters } from "@/ui/format/formatters";
import { saveExcelAmountMappings } from "../../api/gateway";
import { CreateProcedureTypeModal } from "./CreateProcedureTypeModal";

interface ProcedureTypeMappingStepProps {
  procedureMappings: AmountToMap[];
  /** False when the saved mappings could not be read: this import then saves none (EXI-231). */
  savedMappingsRead: boolean;
  procedureTypes: ProcedureType[];
  onMappingComplete: (mapping: Record<string, string>) => void;
  isLoading?: boolean;
}

const IMPORTED_FROM_EXCEL_ID = "imported-from-excel";

export function ProcedureTypeMappingStep({
  procedureMappings,
  savedMappingsRead,
  procedureTypes,
  onMappingComplete,
  isLoading = false,
}: ProcedureTypeMappingStepProps) {
  const { t } = useTranslation("excel-import");
  const { formatCurrency } = useFormatters();
  // What the user chose; an amount left alone keeps its proposed type (EXI-252).
  const [chosenTypes, setChosenTypes] = useState<Record<string, string>>({});
  const typeOf = (row: AmountToMap) =>
    chosenTypes[row.procedure_type_tmp_id] ?? row.proposed_type_id;
  const [showNewTypeModal, setShowNewTypeModal] = useState<{
    tmpId: string;
    amount: number;
  } | null>(null);
  const [availableTypes, setAvailableTypes] = useState<ProcedureType[]>(procedureTypes);

  // Update available types when procedureTypes change
  useEffect(() => {
    setAvailableTypes(procedureTypes);
  }, [procedureTypes]);

  const handleMappingChange = (tmpId: string, amount: number, procedureTypeId: string) => {
    if (procedureTypeId === "create-new") {
      setShowNewTypeModal({ tmpId, amount });
    } else {
      setChosenTypes((prev) => ({
        ...prev,
        [tmpId]: procedureTypeId,
      }));
    }
  };

  const handleTypeCreated = (newType: ProcedureType) => {
    setAvailableTypes((prev) => [...prev, newType]);

    if (showNewTypeModal !== null) {
      setChosenTypes((prev) => ({
        ...prev,
        [showNewTypeModal.tmpId]: newType.id,
      }));
    }

    setShowNewTypeModal(null);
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

  return (
    <div className="space-y-6">
      <div className="p-4 bg-m3-primary/10 rounded-xl">
        <h3 className="font-semibold text-m3-primary">{t("mapping.info_title")}</h3>
        <p className="text-sm text-m3-on-surface-variant mt-2">{t("mapping.info_description")}</p>
      </div>

      {/* Mapping table */}
      <div className="overflow-x-auto">
        <table className="w-full border-collapse">
          <thead>
            <tr className="bg-m3-surface-container-high">
              <th className="px-4 py-3 text-left font-semibold text-neutral-90">
                {t("mapping.amount")}
              </th>
              <th className="px-4 py-3 text-left font-semibold text-neutral-90">
                {t("mapping.procedure_type")}
              </th>
            </tr>
          </thead>
          <tbody>
            {procedureMappings.map((procMapping) => {
              return (
                <tr
                  key={procMapping.procedure_type_tmp_id}
                  className="hover:bg-m3-surface-variant/20"
                >
                  <td className="px-4 py-3 font-mono text-neutral-90">
                    {formatCurrency(procMapping.amount)}
                  </td>
                  <td className="px-4 py-3">
                    <div className="flex items-center gap-2">
                      <select
                        id={`excel-import-mapping-type-${procMapping.procedure_type_tmp_id}`}
                        aria-label={t("mapping.type_for_amount", {
                          amount: formatCurrency(procMapping.amount),
                        })}
                        value={typeOf(procMapping)}
                        onChange={(e) =>
                          handleMappingChange(
                            procMapping.procedure_type_tmp_id,
                            procMapping.amount,
                            e.target.value,
                          )
                        }
                        className="flex-1 px-3 py-2 border border-m3-outline-variant rounded-xl bg-m3-surface text-m3-on-surface text-sm focus:outline-none focus:ring-2 focus:ring-m3-primary/30"
                        disabled={isLoading || showNewTypeModal !== null}
                      >
                        <option value={IMPORTED_FROM_EXCEL_ID}>
                          {t("mapping.imported_from_excel")}
                        </option>
                        {availableTypes.map((type) => (
                          <option key={type.id} value={type.id}>
                            {type.name} ({formatCurrency(procMapping.amount)})
                          </option>
                        ))}
                        <option value="create-new">{t("mapping.create_new")}</option>
                      </select>
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      {/* Modal for creating new type */}
      <CreateProcedureTypeModal
        isOpen={showNewTypeModal !== null}
        defaultAmount={toEuros(showNewTypeModal?.amount ?? 0)}
        onClose={() => setShowNewTypeModal(null)}
        onSuccess={handleTypeCreated}
      />

      {/* Confirmation */}
      <div className="flex gap-2 justify-end pt-4">
        <Button
          id="excel-import-mapping-continue"
          onClick={handleConfirm}
          disabled={isLoading || showNewTypeModal !== null}
        >
          {isLoading ? t("mapping.processing") : t("mapping.continue")}
        </Button>
      </div>
    </div>
  );
}
