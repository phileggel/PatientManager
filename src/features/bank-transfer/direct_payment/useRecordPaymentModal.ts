import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { BankEntryType, ReadPaymentMethod } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { todayIsoDate } from "@/ui/format/formatters";
import { soundService } from "@/ui/sound/soundService";
import {
  type BankEntryFieldErrorKeys,
  bankEntryFieldErrorKeys,
  formatBankManualMatchError,
} from "../shared/errorPresenter";
import { createDirectTransfer } from "./gateway";

const TAG = "[useRecordPaymentModal]";

/** The methods of a direct payment, as the window offers them (DPY-032). */
export const DIRECT_METHODS = ["CHECK", "BANK_CARD", "CASH"] as const;
type DirectMethod = (typeof DIRECT_METHODS)[number];

const ENTRY_TYPES: Record<DirectMethod, BankEntryType> = {
  CHECK: "PATIENT_CHECK",
  BANK_CARD: "PATIENT_CREDIT_CARD",
  CASH: "PATIENT_CASH",
};

const isDirect = (method: ReadPaymentMethod | null): method is DirectMethod =>
  DIRECT_METHODS.some((direct) => direct === method);

/** The window that records the payment of what is ticked; mounted at each opening. */
export function useRecordPaymentModal(
  procedureIds: string[],
  method: ReadPaymentMethod | null,
  onRecorded: () => void,
) {
  const { t } = useTranslation("bank");
  // DPY-020, DPY-021
  const [date, setDateState] = useState(() => todayIsoDate());
  const [chosen, setChosen] = useState<DirectMethod>("CHECK");
  const [submitting, setSubmitting] = useState(false);
  const [fieldErrors, setFieldErrors] = useState<BankEntryFieldErrorKeys>({});
  const known = isDirect(method) ? method : null;

  const setDate = (value: string) => {
    setDateState(value);
    setFieldErrors({});
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFieldErrors({});
    setSubmitting(true);
    try {
      const type = ENTRY_TYPES[known ?? chosen];
      // BSM-026 — no account: the backend sets it.
      const result = await createDirectTransfer("", date, type, procedureIds);
      if (result.success) {
        toastService.show("success", t("transfer.direct.added"));
        onRecorded();
        return;
      }
      // DPY-013 — the window stays, with what it holds.
      const fields = bankEntryFieldErrorKeys(result.error, "direct");
      if (fields) {
        setFieldErrors(fields);
        soundService.play("refused");
        return;
      }
      const { key, params } = formatBankManualMatchError(result.error);
      toastService.show("error", t(key, params));
    } catch (error) {
      logger.error(TAG, "Exception", { error });
      toastService.show("error", t("transfer.error_unknown"));
    } finally {
      setSubmitting(false);
    }
  };

  return {
    date,
    setDate,
    dateError: fieldErrors.transferDate,
    chosen,
    setChosen,
    known,
    submitting,
    handleSubmit,
  };
}
