/**
 * RecordOverpaymentModal — collects refund details and submits the overpayment creation request.
 *
 * Two-step flow:
 *   Step 1 (form): user fills refund date, payment method, bank account, reason.
 *   Step 2 (confirm): summary is shown; confirm button triggers the async gateway call
 *                     with a loading state. The dialog stays open until the call resolves.
 *
 * Using an inline confirmation step (not ConfirmationDialog) so the modal remains mounted
 * during the async window and the confirm button can carry a loading/disabled state.
 *
 * REF-020: the amount shown is the one received, which the refund takes back.
 * REF-030: refundDate validation.
 * REF-040: reason max 255 chars.
 * REF-060: transferType restricted to CreditCard, Check, OutgoingWire.
 * REF-070: bankAccount required; pre-filled as the hook resolves it.
 */

import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { Procedure } from "@/bindings";
import {
  Button,
  DateField,
  IconButton,
  MessageRoom,
  ModalContainer,
  SelectField,
  TextField,
} from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { useRecordOverpaymentModal } from "./useRecordOverpaymentModal";

interface RecordOverpaymentModalProps {
  isOpen: boolean;
  sourceProcedure: Procedure;
  /** Patient display name for the source procedure summary. */
  patientLabel: string;
  onClose: () => void;
  onSuccess: () => void;
}

export function RecordOverpaymentModal({
  isOpen,
  sourceProcedure,
  patientLabel,
  onClose,
  onSuccess,
}: RecordOverpaymentModalProps) {
  const { t } = useTranslation("overpayment");
  const { t: tc } = useTranslation("common");
  const { formatCurrency, formatDate } = useFormatters();

  const {
    refundAmount,
    bankAccounts,
    refundDate,
    setRefundDate,
    transferType,
    setTransferType,
    bankAccountId,
    setBankAccountId,
    reason,
    setReason,
    loading,
    fieldErrors,
    showConfirmation,
    handleSubmit,
    handleConfirm,
    handleCancelConfirmation,
  } = useRecordOverpaymentModal({ sourceProcedure, onSuccess, onClose });

  // REF-020 — the amount the refund takes back, once read.
  const sourceLabel =
    refundAmount == null ? patientLabel : `${patientLabel} — ${formatCurrency(refundAmount)}`;

  const transferTypeOptions = [
    { value: "", label: t("form.select_payment_method") },
    { value: "CreditCard", label: t("payment_method.credit_card") },
    { value: "Check", label: t("payment_method.check") },
    { value: "OutgoingWire", label: t("payment_method.outgoing_wire") },
  ];

  const bankAccountOptions = [
    { value: "", label: t("form.select_bank_account") },
    ...bankAccounts.map((a) => ({ value: a.id, label: a.name })),
  ];

  const selectedBankAccountName = bankAccounts.find((a) => a.id === bankAccountId)?.name ?? "—";

  const selectedTransferTypeLabel =
    transferTypeOptions.find((o) => o.value === transferType)?.label ?? "—";

  return (
    <ModalContainer
      id="record-overpayment-modal"
      isOpen={isOpen}
      onClose={onClose}
      maxWidth="max-w-2xl"
      titleId="record-overpayment-modal-title"
    >
      {/* Header */}
      <div className="flex items-center justify-between p-5">
        <h2
          id="record-overpayment-modal-title"
          className="text-xl font-semibold text-m3-on-surface"
        >
          {showConfirmation ? t("modal.confirm_title") : t("modal.title")}
        </h2>
        <IconButton
          id="record-overpayment-modal-close"
          variant="ghost"
          shape="round"
          size="sm"
          aria-label={t("modal.close_aria_label")}
          icon={<X size={18} />}
          onClick={onClose}
          disabled={loading}
        />
      </div>

      {/* Body */}
      <div className="min-h-0 flex-auto overflow-y-auto p-5 flex flex-col gap-4">
        {!showConfirmation ? (
          /* ── Step 1: Form ── */
          <>
            {/* Source procedure summary */}
            <TextField
              id="sourceProcedurePatient"
              label={t("form.source_procedure")}
              value={`${sourceLabel} (${formatDate(sourceProcedure.procedure_date)})`}
              readOnly
            />

            {/* Refund date (REF-030) */}
            <DateField
              id="refundDate"
              label={t("form.refund_date")}
              value={refundDate}
              onChange={(e) => setRefundDate(e.target.value)}
              disabled={loading}
              error={fieldErrors.refundDate}
            />

            {/* Transfer type (REF-060) */}
            <SelectField
              id="transferType"
              label={t("form.payment_method")}
              options={transferTypeOptions}
              value={transferType}
              onChange={(e) => setTransferType(e.target.value)}
              disabled={loading}
              error={fieldErrors.transferType}
            />

            {/* Bank account (REF-070) */}
            <SelectField
              id="bankAccount"
              label={t("form.bank_account")}
              options={bankAccountOptions}
              value={bankAccountId}
              onChange={(e) => setBankAccountId(e.target.value)}
              disabled={loading}
              error={fieldErrors.bankAccountId}
            />

            {/* Reason (REF-040) */}
            <TextField
              id="reason"
              label={t("form.reason")}
              value={reason}
              onChange={(e) => setReason(e.target.value)}
              disabled={loading}
              error={fieldErrors.reason}
            />
          </>
        ) : (
          /* ── Step 2: Confirmation summary ── */
          <>
            <p className="text-sm text-m3-on-surface-variant">{t("modal.confirm_body")}</p>
            <TextField
              id="confirmPatient"
              label={t("form.source_procedure")}
              value={sourceLabel}
              readOnly
            />
            <TextField
              id="confirmDate"
              label={t("form.refund_date")}
              value={formatDate(refundDate)}
              readOnly
            />
            <TextField
              id="confirmPaymentMethod"
              label={t("form.payment_method")}
              value={selectedTransferTypeLabel}
              readOnly
            />
            <TextField
              id="confirmBankAccount"
              label={t("form.bank_account")}
              value={selectedBankAccountName}
              readOnly
            />
            {reason && (
              <TextField id="confirmReason" label={t("form.reason")} value={reason} readOnly />
            )}
          </>
        )}
      </div>

      <MessageRoom />

      {/* Footer */}
      <div className="flex gap-3 p-5 bg-m3-surface-container-low">
        {!showConfirmation ? (
          <>
            <Button
              id="record-overpayment-cancel"
              type="button"
              onClick={onClose}
              variant="secondary"
              disabled={loading}
              className="flex-1"
            >
              {tc("action.cancel")}
            </Button>
            <Button
              id="record-overpayment-submit"
              type="button"
              onClick={handleSubmit}
              variant="primary"
              loading={loading}
              disabled={loading}
              className="flex-1"
            >
              {t("action.confirm_refund")}
            </Button>
          </>
        ) : (
          <>
            <Button
              id="record-overpayment-confirm-back"
              type="button"
              onClick={handleCancelConfirmation}
              variant="secondary"
              disabled={loading}
              className="flex-1"
            >
              {tc("action.cancel")}
            </Button>
            <Button
              id="record-overpayment-confirm"
              type="button"
              onClick={handleConfirm}
              variant="primary"
              loading={loading}
              disabled={loading || refundAmount == null}
              className="flex-1"
            >
              {t("action.confirm_refund")}
            </Button>
          </>
        )}
      </div>
    </ModalContainer>
  );
}
