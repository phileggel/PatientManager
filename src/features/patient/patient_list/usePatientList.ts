import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { deletePatient } from "../gateway";
import { formatPatientDeletionError, PatientPresenter } from "../shared/presenter";

/**
 * Hook for PatientList component
 * - Reads patient data from store
 * - Applies view-specific toRow() transformation (table format)
 * - Provides deletePatient operation
 *
 * View-dependent: This mapper is specific to how PatientList displays data
 */
export function usePatientList() {
  const { t } = useTranslation("patient");
  const patients = useCacheStore((state) => state.patients);
  const patientsLoading = useCacheStore((state) => state.patientsLoading);
  const funds = useCacheStore((state) => state.funds);

  const patientRows = useMemo(
    () => patients.map((p) => PatientPresenter.toRow(p, funds)),
    [patients, funds],
  );

  const deletePatientHandler = async (id: string) => {
    let result: Awaited<ReturnType<typeof deletePatient>>;
    try {
      result = await deletePatient(id);
    } catch (error) {
      logger.error("[usePatientList] deletePatient threw", { error });
      throw new Error(t("common:error.unknown"));
    }
    if (!result.success) {
      const { key, params } = formatPatientDeletionError(result.error);
      throw new Error(t(key, params) || t("action.delete.failed_fallback"));
    }
  };

  return {
    patientRows,
    patients,
    loading: patientsLoading,
    deletePatient: deletePatientHandler,
  };
}
