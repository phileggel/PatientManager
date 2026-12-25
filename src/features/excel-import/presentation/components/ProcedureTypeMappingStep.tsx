/**
 * ProcedureTypeMappingStep - Maps each unique amount from the parsed Excel to a procedure type.
 *
 * It only shows: useProcedureTypeMapping holds the choices and saves them on confirm.
 */

import { useTranslation } from "react-i18next";
import type { AmountToMap, ProcedureType } from "@/bindings";
import { Button } from "@/ui/components/button";
import { toEuros } from "@/ui/format/amount";
import { useFormatters } from "@/ui/format/formatters";
import { CreateProcedureTypeModal } from "./CreateProcedureTypeModal";
import { CREATE_NEW_TYPE, useProcedureTypeMapping } from "./useProcedureTypeMapping";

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
  const {
    availableTypes,
    typeOf,
    newTypeAmount,
    chooseType,
    closeNewType,
    handleTypeCreated,
    handleConfirm,
  } = useProcedureTypeMapping({
    procedureMappings,
    savedMappingsRead,
    procedureTypes,
    onMappingComplete,
  });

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
              <th className="px-4 py-3 text-left font-semibold text-m3-on-surface">
                {t("mapping.amount")}
              </th>
              <th className="px-4 py-3 text-left font-semibold text-m3-on-surface">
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
                  <td className="px-4 py-3 font-mono text-m3-on-surface">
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
                        onChange={(e) => chooseType(procMapping, e.target.value)}
                        className="flex-1 px-3 py-2 border border-m3-outline-variant rounded-xl bg-m3-surface text-m3-on-surface text-sm focus:outline-none focus:ring-2 focus:ring-m3-primary/30"
                        disabled={isLoading || newTypeAmount !== null}
                      >
                        <option value={IMPORTED_FROM_EXCEL_ID}>
                          {t("mapping.imported_from_excel")}
                        </option>
                        {availableTypes.map((type) => (
                          <option key={type.id} value={type.id}>
                            {type.name} ({formatCurrency(procMapping.amount)})
                          </option>
                        ))}
                        <option value={CREATE_NEW_TYPE}>{t("mapping.create_new")}</option>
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
        isOpen={newTypeAmount !== null}
        defaultAmount={toEuros(newTypeAmount ?? 0)}
        onClose={closeNewType}
        onSuccess={handleTypeCreated}
      />

      {/* Confirmation */}
      <div className="flex gap-2 justify-end pt-4">
        <Button
          id="excel-import-mapping-continue"
          onClick={handleConfirm}
          disabled={isLoading || newTypeAmount !== null}
        >
          {isLoading ? t("mapping.processing") : t("mapping.continue")}
        </Button>
      </div>
    </div>
  );
}
