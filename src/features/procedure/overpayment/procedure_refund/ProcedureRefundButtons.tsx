import { Link } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components";
import { RefundButton } from "./RefundButton";
import type { ProcedureRefund } from "./useProcedureRefund";

interface ProcedureRefundButtonsProps {
  refund: ProcedureRefund;
  disabled: boolean;
}

/** The refund's actions in the footer of the procedure window, after Close. */
export function ProcedureRefundButtons({ refund, disabled }: ProcedureRefundButtonsProps) {
  const { t } = useTranslation("overpayment");

  return (
    <>
      {refund.canRefund && <RefundButton disabled={disabled} onClick={refund.openRefund} />}
      {refund.canLink && (
        <Button
          id="procedure-form-modal-link-refund"
          type="button"
          onClick={refund.openLink}
          variant="primary"
          icon={<Link size={16} />}
          disabled={disabled}
          className="flex-1"
        >
          {t("action.link")}
        </Button>
      )}
      {refund.canCancel && (
        <Button
          id="procedure-form-modal-cancel-refund"
          type="button"
          onClick={refund.openCancel}
          variant="danger"
          disabled={disabled || refund.isReading}
          className="flex-1"
        >
          {refund.linkedRefund ? t("action.cancel_link") : t("action.cancel_refund")}
        </Button>
      )}
    </>
  );
}
