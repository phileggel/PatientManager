import { useTranslation } from "react-i18next";
import type { ReadPayment } from "@/bindings";
import { TextField } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { PAYMENT_METHOD_KEYS } from "../../shared/presenter";

interface RecordedPaymentFieldsProps {
  payment: ReadPayment;
}

/** The payment a procedure is read with (PRO-334), when it can no longer be changed. */
export function RecordedPaymentFields({ payment }: RecordedPaymentFieldsProps) {
  const { t } = useTranslation("procedure");
  const { formatDate } = useFormatters();

  return (
    <div className="grid auto-cols-fr grid-flow-col gap-4">
      <TextField
        id="procedure-form-view-payment-method"
        label={t("form.payment_method")}
        value={t(PAYMENT_METHOD_KEYS[payment.method])}
        readOnly
      />
      {payment.date && (
        <TextField
          id="procedure-form-view-payment-date"
          label={t("form.payment_date")}
          value={formatDate(payment.date)}
          readOnly
        />
      )}
    </div>
  );
}
