import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ProcedureStatistics } from "@/bindings";
import { useBackendRead } from "@/infra/cache/useBackendRead";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { getProcedureStatistics } from "../api/gateway";
import type { ProcedureRow } from "../model/procedure-row.types";
import { formatProcedureOrchestrationError } from "../shared/presenter";

const TAG = "[useProcedureStatistics]";

/**
 * PRO-060 — the statistics of the rows shown, read again when other rows are shown or a
 * procedure changes. The last figures stay until the new ones answer (FE-21); null until
 * the first answer and when a read of other rows is refused.
 */
export function useProcedureStatistics(rows: ProcedureRow[]): ProcedureStatistics | null {
  const { t } = useTranslation("procedure");
  const [statistics, setStatistics] = useState<ProcedureStatistics | null>(null);

  const idsKey = rows.flatMap((row) => row.id ?? []).join(",");
  const read = useCallback(() => getProcedureStatistics(idsKey ? idsKey.split(",") : []), [idsKey]);

  useBackendRead(read, "procedure_updated", (result, isRefresh) => {
    if (result.success) {
      setStatistics(result.data);
      return;
    }
    logger.error(TAG, "statistics not read", { code: result.error.code });
    if (!isRefresh) setStatistics(null);
    const { key, params } = formatProcedureOrchestrationError(result.error);
    toastService.showSilently("error", t(key, params));
  });

  return statistics;
}
