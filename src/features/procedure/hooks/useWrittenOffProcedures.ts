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
  // The read the list answers: another one asked for is under way from that very render.
  const [answered, setAnswered] = useState<string | null>(null);
  const asked = `${reloadKey}`;

  useEffect(() => {
    if (!enabled) {
      setWrittenOff([]);
      setAnswered(null);
      return;
    }
    let cancelled = false;
    logger.debug(TAG, "reading written-off procedures", { reloadKey });
    void getWrittenOffProcedures().then((result) => {
      if (cancelled) return;
      setAnswered(asked);
      if (result.success) {
        setWrittenOff(result.data);
        return;
      }
      logger.error(TAG, "written-off procedures not read", { code: result.error.code });
      setWrittenOff([]);
      const { key, params } = formatProcedureOrchestrationError(result.error);
      toastService.showSilently("error", t(key, params));
    });
    return () => {
      cancelled = true;
    };
  }, [enabled, reloadKey, asked, t]);

  return { writtenOff, loading: enabled && answered !== asked };
}
