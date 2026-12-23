/**
 * ProcedureFormModal — Unified modal for creating, editing and viewing a procedure.
 *
 * mode="create":  ComboboxField for Patient (with inline creation, R9) and Fund
 *                 (search only), calls addProcedure on submit.
 * mode="edit":    ComboboxField for Patient (no inline creation, R29/R32), SelectField
 *                 for Fund, payment fields absent (R30), calls updateProcedure.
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
import type { Procedure } from "@/bindings";
import { logger } from "@/infra/logger";
import {
  AmountField,
  Button,
  ComboboxField,
  DateField,
  ModalContainer,
  SelectField,
  TextField,
} from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { formatPatientLabel } from "../../model";
import { LinkedRefundField } from "../../overpayment/procedure_refund/LinkedRefundField";
import { ProcedureRefundButtons } from "../../overpayment/procedure_refund/ProcedureRefundButtons";
import { ProcedureRefundWindows } from "../../overpayment/procedure_refund/ProcedureRefundWindows";
import { useProcedureRefund } from "../../overpayment/procedure_refund/useProcedureRefund";
import { CreatePatientForm } from "../form/CreatePatientForm";
import { ProcedureFormModalHeader } from "./ProcedureFormModalHeader";
import { useProcedureFormModal } from "./useProcedureFormModal";

interface ProcedureFormModalProps {
  mode: "create" | "edit" | "view" | "overpaid" | "refund";
  procedure?: Procedure | null;
  isOpen: boolean;
  onClose: () => void;
  onSuccess?: () => void;
}

export function ProcedureFormModal({
  mode,
  procedure,
  isOpen,
  onClose,
  onSuccess,
}: ProcedureFormModalProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");
  const { t: tov } = useTranslation("overpayment");
  const { formatCurrency, formatDate } = useFormatters();

  const refund = useProcedureRefund({
    mode,
    procedure,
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
    loading,
    fieldErrors,
    handleSubmit,
    patientModal,
    setPatientModal,
    handlePatientCreated,
  } = useProcedureFormModal({
    mode: mode === "overpaid" || mode === "refund" ? "view" : mode,
    procedure,
    onSuccess,
    onClose,
  });

  const isReadOnlyMode = mode === "view" || mode === "overpaid" || mode === "refund";
  const isRefundMode = mode === "refund";
  const isOverpaidMode = mode === "overpaid";

  const title = (() => {
    if (mode === "create") return t("form.card_title");
    if (mode === "overpaid") return tov("modal.view_title");
    if (mode === "refund") return tov("modal.refund_view_title");
    if (mode === "view") return t("modal.view_title");
    return t("modal.title");
  })();

  const submitLabel = loading ? t("action.updating") : t("action.update");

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
        <ProcedureFormModalHeader title={title} onClose={onClose} />

        {/* Scrollable form body */}
        <form
          id="procedure-form"
          onSubmit={handleSubmit}
          className="min-h-0 flex-auto overflow-y-auto p-5 flex flex-col gap-4"
        >
          {/* Patient — R28, R29, R32 */}
          {isReadOnlyMode ? (
            <TextField
              id="procedure-form-view-patient"
              label={t("form.patient")}
              value={selectedPatient ? formatPatientLabel(selectedPatient) : "—"}
              readOnly
            />
          ) : mode === "create" ? (
            <ComboboxField
              id="procedure-form-patient"
              label={t("form.patient")}
              items={patientItems}
              displayKey="label"
              idKey="id"
              priorityKey="hasSsn"
              value={patientId}
              onChange={handlePatientChange}
              placeholder={t("form.select_patient")}
              onCreateNew={(q) => setPatientModal({ open: true, query: q })}
              createLabel={t("create_patient.submit")}
              noResultLabel={(query) => t("form.no_patient_found", { query })}
              error={fieldErrors.patientId && t(fieldErrors.patientId)}
            />
          ) : (
            <ComboboxField
              id="procedure-form-update-patient"
              label={t("form.patient")}
              items={patientItems}
              displayKey="label"
              idKey="id"
              priorityKey="hasSsn"
              value={patientId}
              onChange={handlePatientChange}
              placeholder={t("form.select_patient")}
              noResultLabel={(query) => t("form.no_patient_found", { query })}
              error={fieldErrors.patientId && t(fieldErrors.patientId)}
            />
          )}

          {/* Fund */}
          {isReadOnlyMode ? (
            <TextField
              id="procedure-form-view-fund"
              label={t("form.fund")}
              value={sortedFunds.find((f) => f.id === fundId)?.fund_identifier ?? "—"}
              readOnly
            />
          ) : mode === "create" ? (
            <ComboboxField
              id="procedure-form-fund"
              label={t("form.fund")}
              items={sortedFunds}
              displayKey="fund_identifier"
              idKey="id"
              searchKeys={["fund_identifier", "name"]}
              value={fundId}
              onChange={setFundId}
              placeholder={t("form.select_fund")}
            />
          ) : (
            <SelectField
              id="procedure-form-update-fund"
              label={t("form.fund")}
              value={fundId}
              onChange={(e) => setFundId(e.target.value)}
              disabled={loading}
              options={[
                { label: t("form.select_fund"), value: "" },
                ...sortedFunds.map((f) => ({
                  label: `${f.fund_identifier} (${f.name})`,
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
              value={billedAmount != null ? formatCurrency(Math.round(billedAmount * 1000)) : "—"}
              readOnly
            />
          ) : (
            <AmountField
              id="procedure-form-amount"
              label={t("form.amount")}
              value={billedAmount}
              onChange={setBilledAmount}
              disabled={loading}
            />
          )}

          {refund.linkedRefund && (
            <LinkedRefundField linkedRefund={refund.linkedRefund} isSource={isOverpaidMode} />
          )}
        </form>

        {/* Footer
            Layout by mode:
            - create/edit: [Cancel secondary] [Add/Update primary]
            - view:        [Close secondary]  [Refund or Link primary?]  [Save primary] (PRO-190)
            - overpaid:    [Close secondary]  [Cancel Refund danger]  [Save primary]
            - refund:      [Close secondary]  [Cancel Refund danger]
            Destructive actions are placed after the neutral close/cancel (M3 convention). */}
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
      </ModalContainer>

      {/* Patient creation modal — create mode only (R9) */}
      {mode === "create" && (
        <CreatePatientForm
          isOpen={patientModal.open}
          initialQuery={patientModal.query}
          onClose={() => setPatientModal({ open: false, query: "" })}
          onSubmit={handlePatientCreated}
        />
      )}

      {procedure && (
        <ProcedureRefundWindows refund={refund} procedure={procedure} patient={selectedPatient} />
      )}
    </>
  );
}
