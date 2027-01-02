import { CircleCheckBig, X } from "lucide-react";
import { Fragment, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import type { Procedure } from "@/bindings";
import {
  AmountField,
  ComboboxField,
  DateField,
  IconButton,
  MessageRoom,
  ModalContainer,
  SelectField,
} from "@/ui/components";
import { toEuros } from "@/ui/format/amount";
import { useFormatters } from "@/ui/format/formatters";
import { CashPaymentNote, CreatePatientForm, PaymentMethodField } from "../form";
import { AddProcedureFooter } from "./AddProcedureFooter";
import { SecondProcedureDialog } from "./SecondProcedureDialog";
import { PATIENT_FIELD_ID, useAddProcedureModal } from "./useAddProcedureModal";

interface AddProcedureModalProps {
  /** Called after each procedure added. */
  onAdded: (procedure: Procedure) => void;
  /** Told whether an addition closes the window: its message is then the caller's to show. */
  onClose: (isJustAdded: boolean) => void;
}

/** A browser submits a form on Enter in a text field, not in a list (PRC-011). */
function submitFromList(e: KeyboardEvent<HTMLFormElement>) {
  if (e.key !== "Enter" || !(e.target instanceof HTMLSelectElement)) return;
  e.preventDefault();
  e.currentTarget.requestSubmit();
}

/**
 * The window that adds procedures, one after the other (PRC). Mounted, it is open: its
 * caller renders it only while the user adds, so that each opening starts afresh.
 */
export function AddProcedureModal({ onAdded, onClose }: AddProcedureModalProps) {
  const { t } = useTranslation("procedure");
  const { formatEuros, formatDate } = useFormatters();
  const add = useAddProcedureModal({ onAdded, onClose });
  const { entry, added, loading, fieldErrors, creation } = add;

  // PRC-013 — what is being saved may come back with a question: the window waits for it.
  const close = () => {
    if (!loading) onClose(false);
  };

  return (
    <>
      <ModalContainer
        id="procedure-form-modal"
        isOpen
        onClose={close}
        maxWidth="max-w-2xl"
        titleId="procedure-form-modal-title"
      >
        <div className="flex items-center justify-between p-5">
          <h2 id="procedure-form-modal-title" className="text-xl font-semibold text-m3-on-surface">
            {t("form.card_title")}
          </h2>
          <IconButton
            id="procedure-form-modal-header-close"
            variant="ghost"
            shape="round"
            size="sm"
            aria-label={t("modal.close_aria_label")}
            icon={<X size={18} />}
            onClick={close}
            disabled={loading}
          />
        </div>

        {/* The fields stay enabled during a call: a disabled one would lose the focus. */}
        <form
          id="procedure-form"
          onSubmit={(e) => {
            e.preventDefault();
            add.addAndContinue();
          }}
          onKeyDown={submitFromList}
          className="min-h-0 flex-auto overflow-y-auto p-5 flex flex-col gap-4"
        >
          {added && (
            <p
              id="procedure-form-added"
              role="status"
              className="flex items-center gap-3 rounded-xl px-4 py-3 text-sm font-medium bg-[var(--color-snackbar-success-bg)] text-[var(--color-snackbar-success-text)]"
            >
              <CircleCheckBig size={20} className="shrink-0" />
              <span>
                {t("form.added", {
                  patient: added.patient,
                  type: added.type,
                  date: formatDate(added.date),
                  amount: formatEuros(toEuros(added.amount)),
                })}
              </span>
            </p>
          )}

          {/* New fields for each procedure: a search field that Enter was pressed in keeps the
              name it shows, whatever its value becomes. */}
          <Fragment key={added?.id}>
            <ComboboxField
              id={PATIENT_FIELD_ID}
              label={t("form.patient")}
              items={add.patientItems}
              displayKey="label"
              idKey="id"
              searchKeys={["name", "label"]}
              priorityKey="hasSsn"
              value={entry.patientId}
              onChange={add.handlePatientChange}
              placeholder={t("form.select_patient")}
              onCreateNew={creation.open}
              createLabel={t("create_patient.submit")}
              noResultLabel={(query) => t("form.no_patient_found", { query })}
              error={fieldErrors.patientId && t(fieldErrors.patientId)}
            />

            <ComboboxField
              id="procedure-form-fund"
              label={t("form.fund")}
              items={add.fundItems}
              displayKey="label"
              idKey="id"
              searchKeys={["fund_identifier", "name", "label"]}
              value={entry.fundId}
              onChange={add.handleFundChange}
              placeholder={t("form.select_fund")}
              noResultLabel={(query) => t("form.no_fund_found", { query })}
              isClearable
            />

            <SelectField
              id="procedure-form-type"
              label={t("form.procedure_type")}
              options={[
                { value: "", label: t("form.no_selection") },
                ...add.procedureTypes.map((type) => ({ value: type.id, label: type.name })),
              ]}
              value={entry.typeId}
              onChange={(e) => add.handleTypeChange(e.target.value)}
              error={fieldErrors.procedureTypeId && t(fieldErrors.procedureTypeId)}
            />

            <div className="grid grid-cols-2 items-start gap-4">
              <DateField
                id="procedure-form-date"
                label={t("form.procedure_date")}
                value={entry.date}
                onChange={(e) => add.handleDateChange(e.target.value)}
                error={fieldErrors.procedureDate && t(fieldErrors.procedureDate)}
              />

              <AmountField
                id="procedure-form-amount"
                label={t("form.amount")}
                value={entry.amount}
                onChange={add.handleAmountChange}
                required
                error={fieldErrors.billedAmount && t(fieldErrors.billedAmount)}
              />
            </div>

            <PaymentMethodField
              id="procedure-form-payment-method"
              value={entry.expectedPaymentMethod}
              onChange={add.handlePaymentMethodChange}
            />
            <CashPaymentNote
              id="procedure-form-cash-payment"
              method={entry.expectedPaymentMethod}
              amount={entry.amount}
            />
          </Fragment>
        </form>

        <MessageRoom />
        <AddProcedureFooter loading={loading} onAddAndClose={add.addAndClose} onClose={close} />
      </ModalContainer>

      {/* The patient created from the window (R9) */}
      <CreatePatientForm
        isOpen={creation.form.open}
        initialQuery={creation.form.query}
        onClose={creation.close}
        onSubmit={creation.create}
      />

      {add.second && (
        <SecondProcedureDialog
          {...add.second}
          onBack={add.goBackToEntry}
          onConfirm={add.confirmSecond}
        />
      )}
    </>
  );
}
