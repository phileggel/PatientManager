import { useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { RESERVED_PROCEDURE_TYPE_ID, useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { soundService } from "@/ui/sound/soundService";
import { deleteProcedureType, reloadProcedureTypes } from "../gateway";
import {
  formatProcedureError,
  formatProcedureTypeDeletionError,
  ProcedureTypePresenter,
} from "../shared/presenter";

/**
 * Hook for ProcedureTypeList component
 * - Reads procedure type data from store, excluding the reserved import-pdf type
 * - Applies view-specific toRow() transformation (table format)
 * - Provides deleteProcedureType operation, error state, and retry
 */
export function useProcedureTypeList() {
  const { t } = useTranslation("procedure-type");
  const procedureTypes = useCacheStore((state) => state.procedureTypes);
  const procedureTypesLoading = useCacheStore((state) => state.procedureTypesLoading);
  const procedureTypesError = useCacheStore((state) => state.procedureTypesError);
  const setProcedureTypes = useCacheStore((state) => state.setProcedureTypes);
  const setProcedureTypesError = useCacheStore((state) => state.setProcedureTypesError);
  const setLoading = useCacheStore((state) => state.setLoading);

  const visibleProcedureTypes = useMemo(
    () => procedureTypes.filter((pt) => pt.id !== RESERVED_PROCEDURE_TYPE_ID),
    [procedureTypes],
  );

  const procedureTypeRows = useMemo(
    () => visibleProcedureTypes.map((pt) => ProcedureTypePresenter.toRow(pt)),
    [visibleProcedureTypes],
  );

  // Translate the typed cache error at render (F27 Layer 4 — `t(key, params)`
  // off the presenter's pure key mapping).
  const errorMessage = useMemo(() => {
    if (!procedureTypesError) return null;
    const { key, params } = formatProcedureError(procedureTypesError);
    return t(key, params);
  }, [procedureTypesError, t]);

  const retry = useCallback(async () => {
    setLoading("procedureTypes", true);
    const result = await reloadProcedureTypes();
    if (result.success) {
      setProcedureTypes(result.data);
      setProcedureTypesError(null);
    } else {
      soundService.play("refused");
      setProcedureTypesError(result.error);
    }
    setLoading("procedureTypes", false);
  }, [setProcedureTypes, setProcedureTypesError, setLoading]);

  const deleteProcedureTypeHandler = useCallback(
    async (id: string) => {
      let result: Awaited<ReturnType<typeof deleteProcedureType>>;
      try {
        result = await deleteProcedureType(id);
      } catch (error) {
        logger.error("[useProcedureTypeList] deleteProcedureType threw", { error });
        throw new Error(t("common:error.unknown"));
      }
      if (!result.success) {
        const { key, params } = formatProcedureTypeDeletionError(result.error);
        throw new Error(t(key, params) || t("action.delete.failed_fallback"));
      }
    },
    [t],
  );

  return {
    procedureTypeRows,
    procedureTypes: visibleProcedureTypes,
    loading: procedureTypesLoading,
    error: errorMessage,
    retry,
    deleteProcedureType: deleteProcedureTypeHandler,
  };
}
