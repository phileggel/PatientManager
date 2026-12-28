/**
 * useProcedureFormSubmit — what Save does in the window that edits or views a procedure.
 */

import { type FormEvent, useCallback } from "react";
import { useTranslation } from "react-i18next";
import type { Procedure } from "@/bindings";
import { toastService } from "@/ui/components/snackbar";
import { toThousandths } from "@/ui/format/amount";
import * as gateway from "../../api/gateway";
import { useProcedureRefusal } from "../../hooks/useProcedureRefusal";

interface ProcedureFormValues {
  patientId: string;
  fundId: string;
  procedureTypeId: string;
  procedureDate: string;
  /** In euros; null while the field holds no number, which the backend refuses (NUM-013). */
  billedAmount: number | null;
}

interface UseProcedureFormSubmitOptions {
  mode: "edit" | "view";
  procedure?: Procedure | null;
  values: ProcedureFormValues;
  onSuccess?: () => void;
  onClose: () => void;
}

export function useProcedureFormSubmit({
  mode,
  procedure,
  values,
  onSuccess,
  onClose,
}: UseProcedureFormSubmitOptions) {
  const { patientId, fundId, procedureTypeId, procedureDate, billedAmount } = values;
  const { t } = useTranslation("procedure");
  const { loading, fieldErrors, setFieldErrors, clearFieldError, send } = useProcedureRefusal();

  // The backend judges the form (TODO-024): Save sends it as it is, whatever is missing.
  const handleSubmit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      if (!procedure) return;
      // View mode: only the type is editable (R26).
      const edited =
        mode === "view"
          ? {
              patient_id: procedure.patient_id,
              fund_id: procedure.fund_id,
              procedure_date: procedure.procedure_date,
              billed_amount: procedure.billed_amount,
            }
          : {
              patient_id: patientId,
              fund_id: fundId || null,
              procedure_date: procedureDate,
              billed_amount: toThousandths(billedAmount),
            };
      const edit = await send(() =>
        gateway.updateProcedure({
          ...edited,
          id: procedure.id,
          procedure_type_id: procedureTypeId,
          // The payment's fields pass through unchanged (PRO-050).
          payment_method: procedure.payment_method,
          fund_reconciliation_date: procedure.fund_reconciliation_date || null,
          confirmed_payment_date: procedure.confirmed_payment_date || null,
          paid_amount: procedure.paid_amount,
          payment_status: procedure.payment_status,
        }),
      );
      if (!edit) return;
      // PRO-255: an edit answered unchanged closes the dialog without a message.
      if (edit.outcome === "Updated") {
        toastService.show("success", t("state.updated"));
        onSuccess?.();
      }
      onClose();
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
      send,
    ],
  );

  return { loading, fieldErrors, setFieldErrors, clearFieldError, handleSubmit };
}
