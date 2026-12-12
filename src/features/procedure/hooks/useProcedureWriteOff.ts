import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { undoProcedureWriteOff, writeOffProcedure } from "../api/gateway";
import type { ProcedureRow } from "../model/procedure-row.types";
import { formatProcedureOrchestrationError } from "../shared/presenter";

const TAG = "[useProcedureWriteOff]";

/** What the confirmation asks: to write a row off (PRO-340) or to undo it (PRO-341). */
export type WriteOffAction = "write_off" | "undo_write_off";

/**
 * #597 — the write-off of a row and its undo, each confirmed first. The
 * dialog stays open when the backend refuses, for a retry; `onDone` runs once
 * the change is stored (the `procedure_updated` event reloads the lists too).
 */
export function useProcedureWriteOff(onDone: () => Promise<void> | void) {
  const { t } = useTranslation("procedure");
  const [pending, setPending] = useState<{ row: ProcedureRow; action: WriteOffAction } | null>(
    null,
  );
  const running = useRef(false);

  const ask = useCallback((row: ProcedureRow, action: WriteOffAction) => {
    setPending({ row, action });
  }, []);

  const cancel = useCallback(() => setPending(null), []);

  const confirm = useCallback(async () => {
    const id = pending?.row.id;
    if (!pending || !id || running.current) return;
    running.current = true;
    try {
      const result =
        pending.action === "write_off"
          ? await writeOffProcedure(id)
          : await undoProcedureWriteOff(id);
      if (!result.success) {
        logger.error(TAG, "write-off change refused", {
          action: pending.action,
          code: result.error.code,
        });
        const { key, params } = formatProcedureOrchestrationError(result.error);
        toastService.show("error", t(key, params));
        return;
      }
      toastService.show("success", t(`action.${pending.action}.done`));
      setPending(null);
      await onDone();
    } finally {
      running.current = false;
    }
  }, [pending, onDone, t]);

  return { pending, ask, cancel, confirm };
}
