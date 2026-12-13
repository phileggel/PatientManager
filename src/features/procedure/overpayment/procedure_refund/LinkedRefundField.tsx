import { useTranslation } from "react-i18next";
import type { LinkedRefund } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { TextField } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";

interface LinkedRefundFieldProps {
  linkedRefund: LinkedRefund;
  /** Shown from the overpaid procedure, or from the line that takes it back. */
  isSource: boolean;
}

/** The other side of a linked refund: the payment that took the money back, or the overpaid procedure. */
export function LinkedRefundField({ linkedRefund, isSource }: LinkedRefundFieldProps) {
  const { t } = useTranslation("overpayment");
  const { formatCurrency, formatDate } = useFormatters();
  const sourcePatient = useCacheStore((state) =>
    state.patients.find((patient) => patient.id === linkedRefund.source_patient_id),
  );

  return isSource ? (
    <TextField
      id="procedure-form-view-taken-back"
      label={t("link.taken_back")}
      value={t("link.taken_back_value", {
        date: formatDate(linkedRefund.payment_date),
        amount: formatCurrency(linkedRefund.refund_amount),
      })}
      readOnly
    />
  ) : (
    <TextField
      id="procedure-form-view-refund-source"
      label={t("link.source")}
      value={t("link.source_value", {
        patient: sourcePatient?.name ?? "—",
        amount: formatCurrency(linkedRefund.source_received_amount),
        date: formatDate(linkedRefund.source_procedure_date),
      })}
      readOnly
    />
  );
}
