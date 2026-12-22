/**
 * LinkRefundModal — the user picks the overpaid procedure a negative line takes back
 * (REF-250 to REF-253): the exact sources first, then the nearby ones to check.
 */

import { useTranslation } from "react-i18next";
import type { Procedure, RefundSourceCandidate } from "@/bindings";
import { Button, Dialog, ErrorNotice } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { RefundSourceRow } from "./RefundSourceRow";
import { useLinkRefundModal } from "./useLinkRefundModal";

interface LinkRefundModalProps {
  /** The procedure of the negative line. */
  line: Procedure;
  patientName: string;
  onClose: () => void;
  onSuccess: () => void;
}

export function LinkRefundModal({ line, patientName, onClose, onSuccess }: LinkRefundModalProps) {
  const { t } = useTranslation("overpayment");
  const { t: tc } = useTranslation("common");
  const { formatCurrency, formatDate } = useFormatters();
  const { sources, loadFailed, linkingId, handleLink } = useLinkRefundModal({
    refundProcedureId: line.id,
    onSuccess,
  });

  const renderSources = (heading: string, list: RefundSourceCandidate[], isExact: boolean) =>
    list.length > 0 && (
      <section className="space-y-2">
        <h4 className="flex items-center gap-2 text-xs font-normal text-m3-on-surface-variant">
          <span className="flex-1 border-t border-m3-outline/20" />
          {heading}
          <span className="flex-1 border-t border-m3-outline/20" />
        </h4>
        <ul className="space-y-2">
          {list.map((source) => (
            <RefundSourceRow
              key={source.procedure_id}
              source={source}
              isExact={isExact}
              loading={linkingId === source.procedure_id}
              disabled={linkingId != null}
              onLink={handleLink}
            />
          ))}
        </ul>
      </section>
    );

  return (
    <Dialog
      id="link-refund-modal"
      isOpen
      onClose={onClose}
      title={t("link.title")}
      maxWidth="max-w-2xl"
      disableClose={linkingId != null}
      actions={
        <Button
          id="link-refund-modal-cancel"
          type="button"
          variant="secondary"
          onClick={onClose}
          disabled={linkingId != null}
        >
          {tc("action.cancel")}
        </Button>
      }
    >
      <div className="space-y-4">
        <p className="text-sm">
          {t("link.line", {
            patient: patientName,
            date: formatDate(line.procedure_date),
            amount: formatCurrency(line.billed_amount),
          })}
        </p>
        {loadFailed && (
          <ErrorNotice id="link-refund-modal-error" variant="text">
            {t("link.load_failed")}
          </ErrorNotice>
        )}
        {!loadFailed && sources == null && (
          <p id="link-refund-modal-loading" className="text-sm">
            {tc("state.loading")}
          </p>
        )}
        {sources && (
          <>
            {renderSources(t("link.exact"), sources.exact, true)}
            {renderSources(t("link.nearby"), sources.nearby, false)}
            {sources.exact.length + sources.nearby.length === 0 && (
              <p id="link-refund-modal-empty" className="text-sm">
                {t("link.none")}
              </p>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
