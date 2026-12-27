import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ListedProcedure } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { getWrittenOffProcedures } from "../api/gateway";
import { formatProcedureOrchestrationError } from "../shared/presenter";

const TAG = "[useWrittenOffProcedures]";

/**
 * #597 — the written-off procedures, whatever their date (PRO-344), read while
 * the switch is on, and read again whenever `reloadKey` changes (a procedure changed).
 */
export function useWrittenOffProcedures(enabled: boolean, reloadKey: number) {
  const { t } = useTranslation("procedure");
  const [writtenOff, setWrittenOff] = useState<ListedProcedure[]>([]);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!enabled) {
      setWrittenOff([]);
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    logger.debug(TAG, "reading written-off procedures", { reloadKey });
    void getWrittenOffProcedures().then((result) => {
      if (cancelled) return;
      setLoading(false);
      if (result.success) {
        setWrittenOff(result.data);
        return;
      }
      logger.error(TAG, "written-off procedures not read", { code: result.error.code });
      setWrittenOff([]);
      const { key, params } = formatProcedureOrchestrationError(result.error);
      toastService.show("error", t(key, params));
    });
    return () => {
      cancelled = true;
    };
  }, [enabled, reloadKey, t]);

  return { writtenOff, loading };
}
