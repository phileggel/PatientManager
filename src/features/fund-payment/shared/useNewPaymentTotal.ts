import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useSelectionRead } from "@/infra/cache/useSelectionRead";
import { toastService } from "@/ui/components/snackbar";
import { getNewFundPaymentTotal } from "../gateway";
import { formatManualManagementError } from "./errorPresenter";

/**
 * FPM-520 — the total of the procedures chosen, as the backend gives it to a new payment:
 * 0 for none, `null` while no total is known. A read that fails says so.
 */
export function useNewPaymentTotal(procedureIds: string[]): number | null {
  const { t } = useTranslation("fund-payment");
  const { data, error } = useSelectionRead(procedureIds, getNewFundPaymentTotal);

  useEffect(() => {
    if (error) toastService.showSilently("error", t(formatManualManagementError(error).key));
  }, [error, t]);

  return procedureIds.length === 0 ? 0 : data;
}
