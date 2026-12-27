import { Plus } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/infra/logger";
import { Button, DateField, SelectField } from "@/ui/components";
import { toastService } from "@/ui/components/snackbar";
import { useFormatters } from "@/ui/format/formatters";
import { ProcedureSelectionModal } from "../select_procedure_modal/SelectProcedureModal";
import { useAddFundPaymentPanel } from "./useAddFundPaymentPanel";

const PROCEDURES_ERROR_ID = "fund-payment-add-procedures-error";

/**
 * AddFundPaymentPanel - Smart Component
 *
 * Fully self-contained:
 * - Gets funds from global store (via hook)
 * - Manages form state (fund, date, procedures)
 * - Manages modal state
 * - Fetches procedures via gateway
 * - Creates payment via gateway
 * - Handles errors via snackbar
 *
 * No props needed - it's completely independent
 */
export function AddFundPaymentPanel() {
  const { t } = useTranslation("fund-payment");
  const { formatCurrency } = useFormatters();

  useEffect(() => {
    logger.info("[AddFundPaymentPanel] Component mounted");
  }, []);

  const {
    selectedFundId,
    setSelectedFundId,
    paymentDate,
    setPaymentDate,
    errors,
    selectedFund,
    fundSelectorLabels,
    selectionTotal,
    hasSelection,
    isModalOpen,
    setIsModalOpen,
    isSubmitting,
    handleOpenSelection,
    handleConfirmSelection,
    handleCreatePayment,
    selectedProcedureIds,
  } = useAddFundPaymentPanel();

  const handleCreatePaymentWithFeedback = async () => {
    const result = await handleCreatePayment();
    if (result?.success) {
      toastService.show("success", t("add.success"));
    } else if (result?.error) {
      // FPM-200 — a refused field shows under it, not in a message.
      toastService.show("error", result.error);
    }
  };

  return (
    <div className="flex flex-col h-full max-h-full overflow-hidden bg-m3-surface-container-low rounded-[28px] shadow-elevation-1">
      <h2 className="shrink-0 px-6 pt-6 pb-2 text-base font-semibold text-m3-on-surface">
        {t("add.card_title")}
      </h2>
      <div className="flex-1 flex flex-col min-h-0 overflow-y-auto px-6 pb-6">
        <form
          id="add-fund-payment-form"
          onSubmit={handleOpenSelection}
          className="flex flex-col gap-6"
        >
          {/* Form inputs section */}
          <fieldset disabled={isSubmitting} className="disabled:opacity-50">
            <div className="flex flex-col gap-6">
              <SelectField
                id="fund"
                label={t("add.fund")}
                value={selectedFundId}
                onChange={(e) => setSelectedFundId(e.target.value)}
                options={fundSelectorLabels}
                error={errors.fund}
              />

              {selectedFund && (
                <div className="px-4 py-3 bg-m3-surface-container rounded-xl">
                  <p className="text-sm font-medium text-m3-on-surface">{selectedFund.fundName}</p>
                </div>
              )}

              <DateField
                id="add-fund-payment-date"
                label={t("add.payment_date")}
                value={paymentDate}
                onChange={(e) => setPaymentDate(e.target.value)}
                error={errors.paymentDate}
              />
            </div>
          </fieldset>

          {/* Action buttons */}
          <div className="flex flex-col gap-8">
            <div className="flex flex-col gap-3">
              <Button
                id="add-fund-payment-select-procedures"
                type="button"
                onClick={handleOpenSelection}
                disabled={isSubmitting}
                aria-describedby={errors.procedures ? PROCEDURES_ERROR_ID : undefined}
                variant="secondary"
                className="flex-1"
              >
                {hasSelection ? t("add.modify_selection") : t("add.select_procedures")}
              </Button>
              {errors.procedures && (
                <p
                  id={PROCEDURES_ERROR_ID}
                  role="alert"
                  className="text-xs text-m3-error mt-1 ml-1"
                >
                  {errors.procedures}
                </p>
              )}

              {/* Selection summary - moved here, closer to select button */}
              {hasSelection ? (
                <div className="flex items-center gap-2 px-4 py-3 bg-m3-surface-container rounded-xl">
                  <span className="text-sm font-medium text-m3-on-surface-variant">
                    {t("add.procedures")}
                  </span>
                  <span className="inline-flex items-center px-2.5 py-0.5 rounded-full text-xs font-bold bg-m3-primary-container text-m3-on-primary-container">
                    {selectedProcedureIds.length}
                  </span>
                  <span className="flex-1" />
                  <span className="text-sm font-medium text-m3-on-surface">
                    {selectionTotal === null ? "—" : formatCurrency(selectionTotal)}
                  </span>
                </div>
              ) : (
                /* FPM-200 — the refusal takes the hint's place. */
                !errors.procedures && (
                  <p className="text-xs text-m3-on-surface-variant ml-1">
                    {t("add.no_procedures_selected")}
                  </p>
                )
              )}
            </div>

            <Button
              id="add-fund-payment-submit"
              type="button"
              onClick={handleCreatePaymentWithFeedback}
              disabled={isSubmitting}
              loading={isSubmitting}
              variant="primary"
              icon={<Plus size={18} />}
              className="flex-1"
            >
              {isSubmitting ? t("add.creating") : t("add.create_button")}
            </Button>
          </div>
        </form>

        {/* Modal managed internally - fetches its own data */}
        <ProcedureSelectionModal
          isOpen={isModalOpen}
          fundId={selectedFundId}
          initialSelectionIds={selectedProcedureIds}
          onConfirm={handleConfirmSelection}
          onCancel={() => setIsModalOpen(false)}
          isSubmitting={isSubmitting}
        />
      </div>
    </div>
  );
}
