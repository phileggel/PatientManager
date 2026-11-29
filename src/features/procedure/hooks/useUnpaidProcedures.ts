import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { UnpaidProcedure } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { getUnpaidProcedures } from "../api/gateway";
import { formatProcedureOrchestrationError } from "../shared/presenter";

const TAG = "[useUnpaidProcedures]";

export interface MonthOfYear {
  month: number;
  year: number;
}

/** A month as the backend reads it, `YYYY-MM`. */
const asMonth = ({ month, year }: MonthOfYear) => `${year}-${String(month).padStart(2, "0")}`;

/**
 * #494 — the unpaid procedures of a period (PRO-330 to PRO-332), read while the
 * switch is on, and read again whenever `reloadKey` changes (a procedure changed).
 */
export function useUnpaidProcedures(
  enabled: boolean,
  period: { from: MonthOfYear; to: MonthOfYear },
  reloadKey: number,
) {
  const { t } = useTranslation("procedure");
  const [unpaid, setUnpaid] = useState<UnpaidProcedure[]>([]);
  const [loading, setLoading] = useState(false);
  const from = asMonth(period.from);
  const to = asMonth(period.to);

  useEffect(() => {
    if (!enabled) {
      setUnpaid([]);
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    logger.debug(TAG, "reading unpaid procedures", { from, to, reloadKey });
    void getUnpaidProcedures(from, to).then((result) => {
      if (cancelled) return;
      setLoading(false);
      if (result.success) {
        setUnpaid(result.data);
        return;
      }
      logger.error(TAG, "unpaid procedures not read", { code: result.error.code });
      setUnpaid([]);
      const { key, params } = formatProcedureOrchestrationError(result.error);
      toastService.show("error", t(key, params));
    });
    return () => {
      cancelled = true;
    };
  }, [enabled, from, to, reloadKey, t]);

  return { unpaid, loading };
}
