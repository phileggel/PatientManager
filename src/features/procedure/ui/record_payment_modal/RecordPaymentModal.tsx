import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { RawProcedure } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { Button, DateField, IconButton, MessageRoom, ModalContainer } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import type { RecordedMethod } from "../../shared/presenter";
import { useRecordPaymentModal } from "./useRecordPaymentModal";

interface RecordPaymentModalProps {
  /** The procedure to save with its payment: as its window shows it, or as it is recorded. */
  procedure: RawProcedure;
  method: RecordedMethod;
  onRecorded: () => void;
  onCancel: () => void;
}

const SUMMARY_KEYS: Record<RecordedMethod, string> = {
  CHECK: "action.record_payment.check",
  BANK_CARD: "action.record_payment.bank_card",
};

/** Asks the date of a procedure's payment, by check or by card (PRC-018, PRC-019). */
export function RecordPaymentModal({
  procedure,
  method,
  onRecorded,
  onCancel,
}: RecordPaymentModalProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");
  const { formatCurrency, formatDate } = useFormatters();
  const patient = useCacheStore((state) =>
    state.patients.find((other) => other.id === procedure.patient_id),
  );
  const form = useRecordPaymentModal(procedure, onRecorded);
  // A payment being saved is not left: it would be recorded with the window gone.
  const close = () => {
    if (!form.loading) onCancel();
  };

  return (
    <ModalContainer
      id="procedure-payment-modal"
      isOpen
      onClose={close}
      maxWidth="max-w-md"
      titleId="procedure-payment-title"
    >
      <div className="flex items-center justify-between p-5">
        <h2 id="procedure-payment-title" className="text-xl font-semibold text-m3-on-surface">
          {t("action.record_payment.title")}
        </h2>
        <IconButton
          id="procedure-payment-close"
          variant="ghost"
          shape="round"
          size="sm"
          aria-label={tc("action.close")}
          icon={<X size={18} />}
          onClick={close}
          disabled={form.loading}
        />
      </div>
      <form
        id="procedure-payment-form"
        onSubmit={form.handleSubmit}
        noValidate
        className="min-h-0 flex-auto overflow-y-auto p-5 flex flex-col gap-4"
      >
        <p id="procedure-payment-summary" className="text-sm text-m3-on-surface-variant">
          {t(SUMMARY_KEYS[method], {
            amount: formatCurrency(procedure.billed_amount ?? 0),
            patient: patient?.name ?? patient?.ssn ?? "—",
            date: formatDate(procedure.procedure_date),
          })}
        </p>
        <DateField
          id="procedure-payment-date"
          label={t("form.payment_date")}
          value={form.date}
          onChange={(e) => form.setDate(e.target.value)}
          disabled={form.loading}
          error={form.dateError && t(form.dateError)}
        />
      </form>
      <MessageRoom />
      <div className="flex gap-3 p-5 bg-m3-surface-container-low">
        <Button
          id="procedure-payment-cancel"
          variant="secondary"
          className="flex-1"
          onClick={close}
          disabled={form.loading}
        >
          {tc("action.cancel")}
        </Button>
        <Button
          id="procedure-payment-submit"
          type="submit"
          form="procedure-payment-form"
          variant="primary"
          className="flex-1"
          loading={form.loading}
          disabled={form.loading}
        >
          {tc("action.save")}
        </Button>
      </div>
    </ModalContainer>
  );
}
