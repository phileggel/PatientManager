import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ProcedureOrchestrationError } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import {
  formatProcedureOrchestrationError,
  type ProcedureFormField,
  procedureFieldErrorKeys,
} from "../shared/presenter";

const TAG = "[useProcedureRefusal]";

/** The i18n keys of the refused fields' messages (F27: the component translates them). */
type FieldErrors = Partial<Record<ProcedureFormField, string>>;

type Answer<T> =
  { success: true; data: T } | { success: false; error: ProcedureOrchestrationError };

/**
 * Sends a procedure to the backend, which judges it (TODO-024), and shows a refusal: a
 * message under each refused field (PRO-120), or a toast when it names none.
 */
export function useProcedureRefusal() {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");
  const [loading, setLoading] = useState(false);
  const [fieldErrors, setFieldErrors] = useState<FieldErrors>({});

  // PRO-120: a refused field's message clears once that field is edited.
  const clearFieldError = useCallback((field: ProcedureFormField) => {
    setFieldErrors((prev) => {
      if (!(field in prev)) return prev;
      const { [field]: _cleared, ...rest } = prev;
      return rest;
    });
  }, []);

  /**
   * The backend's answer, or null once its refusal is shown. A call that throws ends the same.
   * `isHandled` takes a refusal that is a question, not a mistake: nothing is shown of it here.
   */
  const send = useCallback(
    async <T>(
      call: () => Promise<Answer<T>>,
      isHandled?: (refusal: ProcedureOrchestrationError) => boolean,
    ): Promise<T | null> => {
      setFieldErrors({});
      setLoading(true);
      try {
        const answer = await call();
        if (answer.success) return answer.data;
        if (isHandled?.(answer.error)) return null;
        logger.error(`${TAG} Refused`, { code: answer.error.code });
        const fields = procedureFieldErrorKeys(answer.error);
        if (fields) {
          setFieldErrors(fields);
          soundService.play("refused");
          return null;
        }
        const { key, params } = formatProcedureOrchestrationError(answer.error);
        toastService.show("error", t(key, params));
        return null;
      } catch (err) {
        logger.error(`${TAG} Gateway call threw`, { err });
        toastService.show("error", tc("error.unknown"));
        return null;
      } finally {
        setLoading(false);
      }
    },
    [t, tc],
  );

  return { loading, fieldErrors, setFieldErrors, clearFieldError, send };
}
