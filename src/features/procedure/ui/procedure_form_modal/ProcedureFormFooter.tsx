import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components";
import { ProcedureRefundButtons } from "../../overpayment/procedure_refund/ProcedureRefundButtons";
import type { ProcedureRefund } from "../../overpayment/procedure_refund/useProcedureRefund";
import type { ProcedureFormMode } from "./ProcedureFormModalHeader";

interface ProcedureFormFooterProps {
  mode: ProcedureFormMode;
  refund: ProcedureRefund;
  loading: boolean;
  onClose: () => void;
}

/**
 * The buttons of the procedure window.
 * Layout by mode:
 * - create/edit: [Cancel secondary] [Add/Update primary]
 * - view:        [Close secondary]  [Refund or Link primary?]  [Save primary] (PRO-190)
 * - overpaid:    [Close secondary]  [Cancel Refund danger]  [Save primary]
 * - refund:      [Close secondary]  [Cancel Refund danger]
 * Destructive actions are placed after the neutral close/cancel (M3 convention).
 */
export function ProcedureFormFooter({ mode, refund, loading, onClose }: ProcedureFormFooterProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");

  const isReadOnlyMode = mode === "view" || mode === "overpaid" || mode === "refund";
  const isRefundMode = mode === "refund";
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

      {/* Save — create and edit modes */}
      {!isRefundMode &&
        !isReadOnlyMode &&
        (mode === "create" ? (
          <Button
            id="procedure-form-modal-add"
            type="submit"
            form="procedure-form"
            variant="primary"
            loading={loading}
            disabled={loading}
            className="flex-1"
          >
            {loading ? t("action.adding") : t("action.add")}
          </Button>
        ) : (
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
        ))}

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
