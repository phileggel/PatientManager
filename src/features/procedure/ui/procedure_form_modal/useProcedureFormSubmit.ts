/**
 * useProcedureFormSubmit — what Save and Record payment do in the window that edits or views a
 * procedure.
 */

import { type FormEvent, useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ExpectedPaymentMethod, Procedure, RawProcedure } from "@/bindings";
import { toastService } from "@/ui/components/snackbar";
import { toThousandths } from "@/ui/format/amount";
import * as gateway from "../../api/gateway";
import { useProcedureRefusal } from "../../hooks/useProcedureRefusal";
import { recordablePayment } from "../../shared/presenter";

interface ProcedureFormValues {
  patientId: string;
  fundId: string;
  procedureTypeId: string;
  procedureDate: string;
  /** In euros; null while the field holds no number, which the backend refuses (NUM-013). */
  billedAmount: number | null;
  expectedPaymentMethod: ExpectedPaymentMethod;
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
  const { patientId, fundId, procedureTypeId, procedureDate, billedAmount, expectedPaymentMethod } =
    values;
  const { t } = useTranslation("procedure");
  const { loading, fieldErrors, setFieldErrors, clearFieldError, send } = useProcedureRefusal();

  // The procedure to save with its payment, while the window that asks the date is open.
  const [toPay, setToPay] = useState<RawProcedure | null>(null);

  const readForm = useCallback((): RawProcedure | null => {
    if (!procedure) return null;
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
    return {
      ...edited,
      id: procedure.id,
      procedure_type_id: procedureTypeId,
      expected_payment_method: expectedPaymentMethod,
    };
  }, [
    mode,
    procedure,
    procedureTypeId,
    patientId,
    fundId,
    procedureDate,
    billedAmount,
    expectedPaymentMethod,
  ]);

  // PRC-039 — sent with no payment date, the form is always refused: for that date alone when
  // nothing else is missing, and then the date is asked.
  const askPaymentDate = useCallback(async () => {
    const form = readForm();
    if (!form) return;
    await send(
      () => gateway.updateAndPayProcedure(form, ""),
      (refusal) => {
        const isDateAlone =
          refusal.code === "ProcedureInvalid" &&
          refusal.reasons.every((reason) => reason === "PaymentDateEmpty");
        if (isDateAlone) setToPay(form);
        return isDateAlone;
      },
    );
  }, [readForm, send]);

  // The backend judges the form (TODO-024): Save sends it as it is, whatever is missing.
  const handleSubmit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      const form = readForm();
      if (!form) return;
      const edit = await send(() => gateway.updateProcedure(form));
      if (!edit) return;
      // PRO-255: an edit answered unchanged closes the dialog without a message.
      if (edit.outcome === "Updated") {
        toastService.show("success", t("state.updated"));
        onSuccess?.();
      }
      onClose();
    },
    [readForm, t, onSuccess, onClose, send],
  );

  const payableBy =
    mode === "edit"
      ? recordablePayment(procedure?.payment_status, expectedPaymentMethod, billedAmount)
      : null;

  const closePaid = () => {
    setToPay(null);
    onSuccess?.();
    onClose();
  };

  return {
    loading,
    fieldErrors,
    setFieldErrors,
    clearFieldError,
    handleSubmit,
    /** PRC-038 — the method of the payment to record, or null when none can be. */
    payableBy,
    toPay,
    askPaymentDate,
    cancelPayment: () => setToPay(null),
    closePaid,
  };
}
