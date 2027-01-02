import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import type { RawProcedure } from "@/bindings";
import { toastService } from "@/ui/components/snackbar";
import { todayIsoDate } from "@/ui/format/formatters";
import * as gateway from "../../api/gateway";
import { useProcedureRefusal } from "../../hooks/useProcedureRefusal";

/** Saves `procedure` with its payment, on the date asked; mounted at each opening. */
export function useRecordPaymentModal(procedure: RawProcedure, onRecorded: () => void) {
  const { t } = useTranslation("procedure");
  // PRC-026
  const [date, setDateState] = useState(() => todayIsoDate());
  const { loading, fieldErrors, clearFieldError, send } = useProcedureRefusal();

  const setDate = (value: string) => {
    setDateState(value);
    clearFieldError("paymentDate");
  };

  // PRC-039 — refused, the window stays with its value.
  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const isRecorded = await send(() => gateway.updateAndPayProcedure(procedure, date));
    if (!isRecorded) return;
    toastService.show("success", t("action.record_payment.done"));
    onRecorded();
  };

  return { date, setDate, dateError: fieldErrors.paymentDate, loading, handleSubmit };
}
