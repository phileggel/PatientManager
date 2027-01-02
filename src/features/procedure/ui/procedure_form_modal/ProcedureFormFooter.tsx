import { HandCoins } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components";
import { ProcedureRefundButtons } from "../../overpayment/procedure_refund/ProcedureRefundButtons";
import type { ProcedureRefund } from "../../overpayment/procedure_refund/useProcedureRefund";
import type { ProcedureFormMode } from "./ProcedureFormModalHeader";

interface ProcedureFormFooterProps {
  mode: ProcedureFormMode;
  refund: ProcedureRefund;
  loading: boolean;
  /** Absent when no payment can be recorded from it (PRC-038). */
  onRecordPayment?: () => void;
  onClose: () => void;
}

/**
 * The buttons of the procedure window.
 * Layout by mode:
 * - edit:        [Cancel secondary] [Refund or Link primary?]  [Record payment?]  [Update primary]
 * - view:        [Close secondary]  [Refund or Link primary?]  [Save primary] (PRO-190)
 * - overpaid:    [Close secondary]  [Cancel Refund danger]  [Save primary]
 * - refund:      [Close secondary]  [Cancel Refund danger]
 * Destructive actions are placed after the neutral close/cancel (M3 convention).
 */
export function ProcedureFormFooter({
  mode,
  refund,
  loading,
  onRecordPayment,
  onClose,
}: ProcedureFormFooterProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");

  const isReadOnlyMode = mode === "view" || mode === "overpaid" || mode === "refund";
  const isOverpaidMode = mode === "overpaid";
  const submitLabel = loading ? t("action.updating") : t("action.update");

  return (
    <div className="flex gap-3 p-5 bg-m3-surface-container-low">
      {/* Close / Cancel — always leftmost */}
      <Button
        id="procedure-form-modal-close"
        type="button"
        onClick={onClose}
        variant="secondary"
        disabled={loading}
        className="flex-1"
      >
        {isReadOnlyMode ? tc("action.close") : tc("action.cancel")}
      </Button>

      <ProcedureRefundButtons refund={refund} disabled={loading} />

      {onRecordPayment && (
        <Button
          id="procedure-form-modal-record-payment"
          variant="outline"
          icon={<HandCoins size={16} aria-hidden="true" />}
          onClick={onRecordPayment}
          disabled={loading}
          className="whitespace-nowrap"
        >
          {t("action.record_payment.title")}
        </Button>
      )}

      {/* Save — edit mode */}
      {!isReadOnlyMode && (
        <Button
          id="procedure-form-modal-update"
          type="submit"
          form="procedure-form"
          variant="primary"
          loading={loading}
          disabled={loading}
          className="flex-1"
        >
          {submitLabel}
        </Button>
      )}

      {/* Save — view and overpaid modes (procedure_type_id only, PRO-190, REF-190) */}
      {(mode === "view" || isOverpaidMode) && (
        <Button
          id="procedure-form-modal-save-type"
          type="submit"
          form="procedure-form"
          variant="primary"
          loading={loading}
          disabled={loading}
          className="flex-1"
        >
          {submitLabel}
        </Button>
      )}
    </div>
  );
}
