import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { CarePeriod } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { useBackendRead } from "@/infra/cache/useBackendRead";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { deleteFundPaymentGroup, getFundPaymentCarePeriods } from "../gateway";
import { formatManualManagementError } from "../shared/errorPresenter";
import { FundPaymentPresenter } from "../shared/presenter";

/**
 * Hook for FundPaymentList component
 * - Reads groups from store
 * - Reads the payments' care periods (FPM-360), again when a procedure changes
 * - Applies view-specific toRow() transformation
 * - Provides delete operation
 */
export function useFundPaymentList() {
  const { t } = useTranslation("fund-payment");
  const funds = useCacheStore((state) => state.funds);
  const groups = useCacheStore((state) => state.fundPaymentGroups);
  const loading = useCacheStore((state) => state.fundPaymentGroupsLoading);

  const [periods, setPeriods] = useState<CarePeriod[]>([]);
  // Whatever changes a payment's procedures raises this event too.
  useBackendRead(getFundPaymentCarePeriods, "procedure_updated", (result, isRefresh) => {
    if (result.success) {
      setPeriods(result.data);
      return;
    }
    if (!isRefresh) setPeriods([]);
    toastService.showSilently("error", t("list.errors.procedures_fetch_failed"));
  });

  const fundPaymentRows = useMemo(() => {
    const periodOf = new Map(periods.map((period) => [period.group_id, period]));
    return groups.map((g) => FundPaymentPresenter.toRow(g, funds, periodOf.get(g.id)));
  }, [groups, funds, periods]);

  // Toast-in-hook like the sibling flows (`useEditFundPaymentModal`,
  // `useAddFundPaymentPanel`); returns whether the delete succeeded so the
  // caller can keep the confirmation dialog open for a retry on failure.
  const deleteGroupHandler = async (id: string, fundName: string): Promise<boolean> => {
    const result = await deleteFundPaymentGroup(id);
    if (!result.success) {
      logger.error("[FundPaymentList] Delete fund payment group failed", {
        code: result.error.code,
        groupId: id,
      });
      toastService.show("error", t(formatManualManagementError(result.error).key));
      return false;
    }
    toastService.show("success", t("list.delete.success", { fundName }));
    return true;
  };

  return {
    fundPaymentRows,
    groups,
    loading,
    deleteGroup: deleteGroupHandler,
  };
}
