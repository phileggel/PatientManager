/**
 * CancelRefundDialog — confirmation dialog for cancelling an overpayment refund (REF-210),
 * or the link of a negative line to the procedure it takes back (REF-256).
 *
 * Receives `sourceProcedureId` — the ID of the original overpaid procedure.
 * The cancel cascade is triggered via `gateway.cancelOverpayment()`.
 *
 * Uses Dialog directly (not ConfirmationDialog) so the confirm button can carry
 * a loading state — ConfirmationDialog calls onCancel synchronously on confirm,
 * which would close the dialog before the async operation completes.
 */

import { useTranslation } from "react-i18next";
import type { LinkedRefund } from "@/bindings";
import { Button, Dialog } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { statusNameKey } from "../shared/presenter";
import { useCancelRefundDialog } from "./useCancelRefundDialog";

interface CancelRefundDialogProps {
  isOpen: boolean;
  sourceProcedureId: string;
  /** The link cancelled, null for another refund. */
  linkedRefund: LinkedRefund | null;
  onClose: () => void;
  onSuccess: () => void;
}

export function CancelRefundDialog({
  isOpen,
  sourceProcedureId,
  linkedRefund,
  onClose,
  onSuccess,
}: CancelRefundDialogProps) {
  const { t } = useTranslation("overpayment");
  const { t: tc } = useTranslation("common");

  const { formatCurrency, formatDate } = useFormatters();

  const { loading, handleConfirm } = useCancelRefundDialog({
    sourceProcedureId,
    isLink: linkedRefund != null,
    onSuccess,
    onClose,
  });

  const actions = (
    <div className="flex items-center justify-end gap-3">
      <Button id="cancel-refund-dialog-cancel" variant="ghost" onClick={onClose} disabled={loading}>
        {tc("action.cancel")}
      </Button>
      <Button
        id="cancel-refund-dialog-confirm"
        variant="danger"
        onClick={handleConfirm}
        loading={loading}
        disabled={loading}
      >
        {linkedRefund ? t("action.cancel_link") : t("action.cancel_refund")}
      </Button>
    </div>
  );

  return (
    <Dialog
      id="cancel-refund-dialog"
      isOpen={isOpen}
      onClose={onClose}
      title={linkedRefund ? t("action.cancel_link") : t("modal.cancel_title")}
      actions={actions}
      disableClose={loading}
    >
      <p className="text-sm">
        {linkedRefund
          ? t("link.cancel_body", {
              date: formatDate(linkedRefund.source_procedure_date),
              status: t(statusNameKey(linkedRefund.source_status_once_cancelled)),
              amount: formatCurrency(linkedRefund.refund_amount),
              payment_date: formatDate(linkedRefund.payment_date),
            })
          : t("modal.cancel_body")}
      </p>
    </Dialog>
  );
}
