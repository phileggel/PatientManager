import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { deleteFund } from "../gateway";
import { FundPresenter, formatFundDeletionError } from "../shared/presenter";

/**
 * Hook for FundList component
 * - Reads fund data from store
 * - Applies view-specific toRow() transformation (table format)
 * - Provides deleteFund operation
 *
 * View-dependent: This mapper is specific to how FundList displays data
 */
export function useFundList() {
  const { t } = useTranslation("fund");
  const funds = useCacheStore((state) => state.funds);
  const fundsLoading = useCacheStore((state) => state.fundsLoading);

  const fundRows = useMemo(() => funds.map((f) => FundPresenter.toRow(f)), [funds]);

  const deleteFundHandler = async (id: string) => {
    let result: Awaited<ReturnType<typeof deleteFund>>;
    try {
      result = await deleteFund(id);
    } catch (error) {
      logger.error("[useFundList] deleteFund threw", { error });
      throw new Error(t("common:error.unknown"));
    }
    if (!result.success) {
      const { key, params } = formatFundDeletionError(result.error);
      throw new Error(t(key, params));
    }
  };

  return {
    fundRows,
    funds,
    loading: fundsLoading,
    deleteFund: deleteFundHandler,
  };
}
