import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import {
  Button,
  DateField,
  IconButton,
  MessageRoom,
  ModalContainer,
  SegmentedControl,
} from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { READ_METHOD_KEYS } from "../shared/presenter";
import type { AwaitedState } from "./useAwaitedList";
import { DIRECT_METHODS, useRecordPaymentModal } from "./useRecordPaymentModal";

interface RecordPaymentModalProps {
  awaited: AwaitedState;
  onRecorded: () => void;
  onCancel: () => void;
}

/** The payment of the ticked procedures: its date, and its method when none gives it (DPY-032). */
export function RecordPaymentModal({ awaited, onRecorded, onCancel }: RecordPaymentModalProps) {
  const { t } = useTranslation("bank");
  const { t: tCommon } = useTranslation("common");
  const { formatCurrency, formatDate } = useFormatters();
  const { ticked, tickedIds, method, patientOf, totalAmountMillis } = awaited;
  const form = useRecordPaymentModal(tickedIds, method, onRecorded);
  // A payment being saved is not left: it would be recorded with the window gone.
  const close = () => {
    if (!form.submitting) onCancel();
  };

  const count = ticked.length;
  const only = count === 1 ? ticked[0] : undefined;
  const patient = only && patientOf.get(only.patient_id);
  const payment = t(`transfer.direct.record.payment.${(form.known ?? "ANY").toLowerCase()}`, {
    count,
  });
  const amount = totalAmountMillis !== null && formatCurrency(totalAmountMillis);

  return (
    <ModalContainer
      id="direct-payment-record-modal"
      isOpen
      onClose={close}
      maxWidth="max-w-md"
      titleId="direct-payment-record-title"
    >
      <div className="flex items-center justify-between p-5">
        <h2 id="direct-payment-record-title" className="text-xl font-semibold text-m3-on-surface">
          {t("transfer.direct.save")}
        </h2>
        <IconButton
          id="direct-payment-record-close"
          variant="ghost"
          shape="round"
          size="sm"
          aria-label={tCommon("action.close")}
          icon={<X size={18} />}
          onClick={close}
          disabled={form.submitting}
        />
      </div>
      <form
        id="direct-payment-record-form"
        onSubmit={form.handleSubmit}
        noValidate
        className="min-h-0 flex-auto overflow-y-auto p-5 flex flex-col gap-4"
      >
        {/* BSM-072 — no sentence while the backend's total is unknown. */}
        {amount && (
          <p id="direct-payment-record-summary" className="text-sm text-m3-on-surface-variant">
            {only
              ? t("transfer.direct.record.one", {
                  payment,
                  amount,
                  patient: patient?.name ?? patient?.ssn ?? "—",
                  date: formatDate(only.procedure_date),
                })
              : t("transfer.direct.record.several", { payment, amount, count })}
          </p>
        )}
        {!form.known && (
          <div className="flex flex-col gap-1">
            {/* The group below carries the same name for a screen reader. */}
            <span className="m3-input-label" aria-hidden="true">
              {t("procedure:form.payment_method")}
            </span>
            <SegmentedControl
              id="direct-payment-record-method"
              label={t("procedure:form.payment_method")}
              options={DIRECT_METHODS.map((value) => ({
                value,
                label: t(READ_METHOD_KEYS[value]),
              }))}
              value={form.chosen}
              onChange={form.setChosen}
              disabled={form.submitting}
            />
          </div>
        )}
        <DateField
          id="direct-payment-record-date"
          label={t("procedure:form.payment_date")}
          value={form.date}
          onChange={(e) => form.setDate(e.target.value)}
          disabled={form.submitting}
          error={form.dateError && t(form.dateError)}
        />
      </form>
      <MessageRoom />
      <div className="flex gap-3 p-5 bg-m3-surface-container-low">
        <Button
          id="direct-payment-record-cancel"
          type="button"
          variant="secondary"
          className="flex-1"
          onClick={close}
          disabled={form.submitting}
        >
          {tCommon("action.cancel")}
        </Button>
        <Button
          id="direct-payment-record-submit"
          type="submit"
          form="direct-payment-record-form"
          variant="primary"
          className="flex-1"
          loading={form.submitting}
          disabled={form.submitting || count === 0}
        >
          {tCommon("action.save")}
        </Button>
      </div>
    </ModalContainer>
  );
}
