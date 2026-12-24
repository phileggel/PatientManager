/**
 * useProcedureFormSubmit — what Save does in the procedure modal, for its three modes,
 * and what a refusal shows: the messages under the fields, and a toast.
 */

import { type FormEvent, useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Procedure, ProcedureEdit, ProcedureOrchestrationError } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { toThousandths } from "@/ui/format/amount";
import * as gateway from "../../api/gateway";
import {
  formatProcedureOrchestrationError,
  type ProcedureFormField,
  procedureFieldErrorKeys,
} from "../../shared/presenter";

const TAG = "[useProcedureFormSubmit]";

/** The i18n keys of the refused fields' messages (F27: the component translates them). */
type FieldErrors = Partial<Record<ProcedureFormField, string>>;

interface ProcedureFormValues {
  patientId: string;
  fundId: string;
  procedureTypeId: string;
  procedureDate: string;
  /** In euros; null while the field holds no number, which the backend refuses (NUM-013). */
  billedAmount: number | null;
}

interface UseProcedureFormSubmitOptions {
  mode: "create" | "edit" | "view";
  procedure?: Procedure | null;
  values: ProcedureFormValues;
  /** Empties the fields once a procedure is added. */
  reset: () => void;
  onSuccess?: () => void;
  onClose: () => void;
}

export function useProcedureFormSubmit({
  mode,
  procedure,
  values,
  reset,
  onSuccess,
  onClose,
}: UseProcedureFormSubmitOptions) {
  const { patientId, fundId, procedureTypeId, procedureDate, billedAmount } = values;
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

  // A thrown call (IPC failure) ends like a refused one: loading cleared, an error shown (PRO-050, PRO-190).
  const callGateway = useCallback(
    async <T>(call: () => Promise<T>): Promise<T | null> => {
      try {
        return await call();
      } catch (err) {
        logger.error(`${TAG} Gateway call threw`, { err });
        toastService.show("error", tc("error.unknown"));
        return null;
      } finally {
        setLoading(false);
      }
    },
    [tc],
  );

  // A refusal (PRO-120): each refused field gets its message under it, and a toast says why.
  const showRefusal = useCallback(
    (error: ProcedureOrchestrationError, context: string) => {
      logger.error(`${TAG} Refused`, { context, code: error.code });
      const fieldKeys = procedureFieldErrorKeys(error);
      if (fieldKeys) setFieldErrors(fieldKeys);
      const { key, params } = formatProcedureOrchestrationError(error);
      toastService.show("error", t(key, params));
    },
    [t],
  );

  // PRO-255: an edit answered unchanged closes the dialog without a message.
  const finishEdit = useCallback(
    (edit: ProcedureEdit) => {
      if (edit.outcome === "Updated") {
        toastService.show("success", t("state.updated"));
        onSuccess?.();
      }
      onClose();
    },
    [t, onSuccess, onClose],
  );

  // The backend judges the form (TODO-024): Save sends it as it is, whatever is missing.
  const handleSubmit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      if (mode !== "create" && !procedure) return;
      setFieldErrors({});
      setLoading(true);

      if (mode === "view" && procedure) {
        // View mode: only procedure_type_id is editable (R26)
        const result = await callGateway(() =>
          gateway.updateProcedure({
            id: procedure.id,
            patient_id: procedure.patient_id,
            fund_id: procedure.fund_id,
            procedure_type_id: procedureTypeId,
            procedure_date: procedure.procedure_date,
            billed_amount: procedure.billed_amount,
            payment_method: procedure.payment_method,
            fund_reconciliation_date: procedure.fund_reconciliation_date || null,
            confirmed_payment_date: procedure.confirmed_payment_date || null,
            paid_amount: procedure.paid_amount,
            payment_status: procedure.payment_status,
          }),
        );
        if (!result) return;
        if (!result.success) {
          showRefusal(result.error, "Error updating procedure type in view mode");
          return;
        }
        finishEdit(result.data);
        return;
      }

      if (mode === "create") {
        const result = await callGateway(() =>
          gateway.addProcedure(
            patientId,
            fundId || null,
            procedureTypeId,
            procedureDate,
            toThousandths(billedAmount),
          ),
        );
        if (!result) return;
        if (!result.success) {
          showRefusal(result.error, "Error submitting");
          return;
        }
        logger.info(`${TAG} Procedure added`, { id: result.data.id });
        reset();
        toastService.show("success", t("state.added"));
        onSuccess?.();
        onClose();
        return;
      }

      if (!procedure) return;
      // Edit mode: payment fields passed through unchanged from original procedure (PRO-050)
      const result = await callGateway(() =>
        gateway.updateProcedure({
          id: procedure.id,
          patient_id: patientId,
          fund_id: fundId || null,
          procedure_type_id: procedureTypeId,
          procedure_date: procedureDate,
          billed_amount: toThousandths(billedAmount),
          payment_method: procedure.payment_method,
          fund_reconciliation_date: procedure.fund_reconciliation_date || null,
          confirmed_payment_date: procedure.confirmed_payment_date || null,
          paid_amount: procedure.paid_amount,
          payment_status: procedure.payment_status,
        }),
      );
      if (!result) return;
      if (!result.success) {
        showRefusal(result.error, "Error submitting");
        return;
      }
      finishEdit(result.data);
    },
    [
      mode,
      procedure,
      procedureTypeId,
      patientId,
      fundId,
      procedureDate,
      billedAmount,
      t,
      onSuccess,
      onClose,
      reset,
      callGateway,
      showRefusal,
      finishEdit,
    ],
  );

  return { loading, fieldErrors, setFieldErrors, clearFieldError, handleSubmit };
}
