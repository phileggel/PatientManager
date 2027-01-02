/**
 * ProcedureFormModal — the window that edits or views a procedure (`add_procedure_modal/`
 * adds one).
 *
 * mode="edit":    ComboboxField for Patient (no inline creation, R29/R32), SelectField
 *                 for Fund, calls updateProcedure.
 *                 Shows "Refund" button for ImportFundPaid status (REF-010).
 * mode="view":    procedure_type_id editable only (R26), all other fields read-only,
 *                 patient displayed as "NOM (INS)" (R28), calls updateProcedure.
 *                 Shows "Refund" button for FundPaid/PartiallyFundPaid status (REF-010),
 *                 "Link to a procedure" for a negative line of a payment (REF-250).
 * mode="overpaid": procedure_type_id editable only; shows "Cancel Refund" button (REF-190),
 *                 "Cancel the link" when the refund is a linked one (REF-256).
 * mode="refund":  all fields read-only; shows the same cancel button only (REF-200).
 */

import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { Procedure, ProcedureActions, ReadPayment } from "@/bindings";
import { logger } from "@/infra/logger";
import {
  AmountField,
  DateField,
  MessageRoom,
  ModalContainer,
  SelectField,
  TextField,
} from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { formatFundLabel } from "../../model";
import { LinkedRefundField } from "../../overpayment/procedure_refund/LinkedRefundField";
import { ProcedureRefundWindows } from "../../overpayment/procedure_refund/ProcedureRefundWindows";
import { useProcedureRefund } from "../../overpayment/procedure_refund/useProcedureRefund";
import { CashPaymentNote, PaymentMethodField, RecordedPaymentFields } from "../form";
import { RecordPaymentModal } from "../record_payment_modal/RecordPaymentModal";
import { ProcedureFormFooter } from "./ProcedureFormFooter";
import { ProcedureFormModalHeader, type ProcedureFormMode } from "./ProcedureFormModalHeader";
import { ProcedurePatientField } from "./ProcedurePatientField";
import { useProcedureFormModal } from "./useProcedureFormModal";

interface ProcedureFormModalProps {
  mode: ProcedureFormMode;
  procedure?: Procedure | null;
  /** The payment the procedure is read with (PRO-334). */
  payment?: ReadPayment;
  /** A cash payment pays it, and no other procedure (PRO-361). */
  isPaidByOwnCash?: boolean;
  /** What may be done with the procedure, as the backend listed it. */
  actions?: ProcedureActions;
  isOpen: boolean;
  onClose: () => void;
  onSuccess?: () => void;
}

export function ProcedureFormModal({
  mode,
  procedure,
  payment,
  isPaidByOwnCash = false,
  actions,
  isOpen,
  onClose,
  onSuccess,
}: ProcedureFormModalProps) {
  const { t } = useTranslation("procedure");
  const { formatEuros, formatDate } = useFormatters();

  const refund = useProcedureRefund({
    mode,
    procedure,
    actions,
    isOpen,
    onDone: () => {
      onSuccess?.();
      onClose();
    },
  });

  useEffect(() => {
    logger.info("[ProcedureFormModal] Mounted");
  }, []);

  const {
    patientItems,
    sortedFunds,
    procedureTypes,
    selectedPatient,
    patientId,
    handlePatientChange,
    fundId,
    setFundId,
    procedureTypeId,
    handleProcedureTypeChange,
    procedureDate,
    setProcedureDate,
    billedAmount,
    setBilledAmount,
    expectedPaymentMethod,
    setExpectedPaymentMethod,
    loading,
    fieldErrors,
    handleSubmit,
    payableBy,
    toPay,
    askPaymentDate,
    cancelPayment,
    closePaid,
  } = useProcedureFormModal({
    mode: mode === "edit" ? "edit" : "view",
    procedure,
    isPaidByOwnCash,
    onSuccess,
    onClose,
  });

  const isReadOnlyMode = mode === "view" || mode === "overpaid" || mode === "refund";
  const isOverpaidMode = mode === "overpaid";

  // Overpaid mode: procedure_type_id is editable (REF-190), same as view mode
  // Refund mode: all read-only (REF-200)
  const isProcedureTypeEditable = mode !== "refund";

  const procedureTypeOptions = [
    { value: "", label: t("form.no_selection") },
    ...procedureTypes.map((pt) => ({ value: pt.id, label: pt.name })),
  ];

  return (
    <>
      <ModalContainer
        id="procedure-form-modal"
        isOpen={isOpen}
        onClose={onClose}
        maxWidth="max-w-2xl"
        titleId="procedure-form-modal-title"
      >
        <ProcedureFormModalHeader mode={mode} onClose={onClose} />

        {/* Scrollable form body */}
        <form
          id="procedure-form"
          onSubmit={handleSubmit}
          className="min-h-0 flex-auto overflow-y-auto p-5 flex flex-col gap-4"
        >
          <ProcedurePatientField
            isReadOnly={isReadOnlyMode}
            items={patientItems}
            patient={selectedPatient}
            patientId={patientId}
            onChange={handlePatientChange}
            error={fieldErrors.patientId && t(fieldErrors.patientId)}
          />

          {/* Fund */}
          {isReadOnlyMode ? (
            <TextField
              id="procedure-form-view-fund"
              label={t("form.fund")}
              value={sortedFunds.find((f) => f.id === fundId)?.fund_identifier ?? "—"}
              readOnly
            />
          ) : (
            <SelectField
              id="procedure-form-update-fund"
              label={t("form.fund")}
              value={fundId}
              onChange={(e) => setFundId(e.target.value)}
              disabled={loading}
              options={[
                { label: t("form.no_fund"), value: "" },
                ...sortedFunds.map((f) => ({
                  label: formatFundLabel(f),
                  value: f.id,
                })),
              ]}
            />
          )}

          {/* Procedure Type — editable except in refund mode (R26, REF-190, REF-200) */}
          {isProcedureTypeEditable ? (
            <SelectField
              id="procedure-form-type"
              label={t("form.procedure_type")}
              options={procedureTypeOptions}
              value={procedureTypeId}
              onChange={(e) => handleProcedureTypeChange(e.target.value)}
              disabled={loading}
              error={fieldErrors.procedureTypeId && t(fieldErrors.procedureTypeId)}
            />
          ) : (
            <TextField
              id="procedure-form-view-type"
              label={t("form.procedure_type")}
              value={procedureTypes.find((pt) => pt.id === procedureTypeId)?.name ?? "—"}
              readOnly
            />
          )}

          <div className="grid grid-cols-2 items-start gap-4">
            {/* Date */}
            {isReadOnlyMode ? (
              <TextField
                id="procedure-form-view-date"
                label={t("form.procedure_date")}
                value={procedureDate ? formatDate(procedureDate) : "—"}
                readOnly
              />
            ) : (
              <DateField
                id="procedure-form-date"
                label={t("form.procedure_date")}
                value={procedureDate}
                onChange={(e) => setProcedureDate(e.target.value)}
                disabled={loading}
                error={fieldErrors.procedureDate && t(fieldErrors.procedureDate)}
              />
            )}

            {/* Amount */}
            {isReadOnlyMode ? (
              <TextField
                id="procedure-form-view-amount"
                label={t("form.amount")}
                value={billedAmount != null ? formatEuros(billedAmount) : "—"}
                readOnly
              />
            ) : (
              <AmountField
                id="procedure-form-amount"
                label={t("form.amount")}
                value={billedAmount}
                onChange={setBilledAmount}
                disabled={loading}
                required
                error={fieldErrors.billedAmount && t(fieldErrors.billedAmount)}
              />
            )}
          </div>

          {/* Payment — PRO-253, PRO-334 */}
          {actions?.can_change_expected_payment_method ? (
            <>
              <PaymentMethodField
                id="procedure-form-payment-method"
                value={expectedPaymentMethod}
                onChange={setExpectedPaymentMethod}
                disabled={loading}
              />
              {procedure && (
                <CashPaymentNote
                  id="procedure-form-cash-payment"
                  method={expectedPaymentMethod}
                  amount={billedAmount}
                  recorded={{
                    status: procedure.payment_status,
                    procedureDate: procedure.procedure_date,
                    isPaidByOwnCash,
                    paidOn: payment?.date ?? null,
                  }}
                />
              )}
            </>
          ) : (
            payment && <RecordedPaymentFields payment={payment} />
          )}

          {refund.linkedRefund && (
            <LinkedRefundField linkedRefund={refund.linkedRefund} isSource={isOverpaidMode} />
          )}
        </form>

        <MessageRoom />
        <ProcedureFormFooter
          mode={mode}
          refund={refund}
          loading={loading}
          onRecordPayment={payableBy ? askPaymentDate : undefined}
          onClose={onClose}
        />
      </ModalContainer>

      {toPay && payableBy && (
        <RecordPaymentModal
          procedure={toPay}
          method={payableBy}
          onCancel={cancelPayment}
          onRecorded={closePaid}
        />
      )}

      {procedure && (
        <ProcedureRefundWindows refund={refund} procedure={procedure} patient={selectedPatient} />
      )}
    </>
  );
}
