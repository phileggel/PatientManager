import { useTranslation } from "react-i18next";
import type { ExpectedPaymentMethod } from "@/bindings";
import { SegmentedControl } from "@/ui/components";
import { EXPECTED_PAYMENT_METHODS, PAYMENT_METHOD_KEYS } from "../../shared/presenter";

interface PaymentMethodFieldProps {
  id: string;
  value: ExpectedPaymentMethod;
  onChange: (method: ExpectedPaymentMethod) => void;
  disabled?: boolean;
}

/** How a procedure is to be paid (PRO-221), the four choices in view. */
export function PaymentMethodField({ id, value, onChange, disabled }: PaymentMethodFieldProps) {
  const { t } = useTranslation("procedure");

  return (
    <div className="flex flex-col gap-1">
      {/* The group below carries the same name for a screen reader. */}
      <span className="m3-input-label" aria-hidden="true">
        {t("form.payment_method")}
      </span>
      <SegmentedControl
        id={id}
        label={t("form.payment_method")}
        options={EXPECTED_PAYMENT_METHODS.map((method) => ({
          value: method,
          label: t(PAYMENT_METHOD_KEYS[method]),
        }))}
        value={value}
        onChange={onChange}
        disabled={disabled}
      />
    </div>
  );
}
