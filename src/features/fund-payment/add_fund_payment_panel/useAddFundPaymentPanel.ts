import { type SyntheticEvent, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Procedure } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { createFundPayment } from "../gateway";
import {
  formatManualManagementError,
  type PaymentFieldErrors,
  paymentFieldErrorKeys,
} from "../shared/errorPresenter";
import { FundPaymentPresenter } from "../shared/presenter";

export function useAddFundPaymentPanel() {
  const { t } = useTranslation("fund-payment");

  // get the existing funds
  const funds = useCacheStore((state) => state.funds);

  // form states
  const [selectedFundId, setSelectedFundId] = useState("");
  const [paymentDate, setPaymentDate] = useState("");
  const [errors, setErrors] = useState<PaymentFieldErrors>({});

  // modal states
  const [selectedProcedures, setSelectedProcedures] = useState<Procedure[]>([]);
  const [isModalOpen, setIsModalOpen] = useState(false);
  const [isSubmitting, setIsSubmitting] = useState(false);

  const selectedFund = useMemo(() => {
    const fund = funds.find((f) => f.id === selectedFundId);
    return FundPaymentPresenter.toDisplayData(fund);
  }, [selectedFundId, funds]);

  const fundSelectorLabels = useMemo(() => {
    return FundPaymentPresenter.toSelectorOptions(funds, t("form.select_fund"));
  }, [funds, t]);

  const selectionSummary = useMemo(() => {
    return FundPaymentPresenter.toSelectionSummary(selectedProcedures);
  }, [selectedProcedures]);

  // FPM-510 — the picker reopens with the selection pinned at the top (#622).
  const selectedProcedureIds = useMemo(
    () => selectedProcedures.map((p) => p.id),
    [selectedProcedures],
  );

  const hasSelection = !selectionSummary.isEmpty;

  // Another fund starts with no procedure chosen (FPM-110); no fund keeps the choice,
  // as the save is refused (FPM-200a).
  const handleFundChange = (value: string) => {
    if (value && selectedProcedures.some((p) => p.fund_id !== value)) setSelectedProcedures([]);
    setSelectedFundId(value);
    if (errors.fund) {
      setErrors((prev) => ({ ...prev, fund: undefined }));
    }
  };

  // Clear errors when user changes date
  const handleDateChange = (value: string) => {
    setPaymentDate(value);
    if (errors.paymentDate) {
      setErrors((prev) => ({ ...prev, paymentDate: undefined }));
    }
  };

  // The picker lists a fund's procedures up to the date: it opens once both are
  // chosen (display state; the backend judges the form on save, FPM-200).
  const handleOpenSelection = (e?: SyntheticEvent) => {
    e?.preventDefault();
    const missing: PaymentFieldErrors = {
      ...(selectedFundId ? {} : { fund: t("form.fund_required") }),
      ...(paymentDate ? {} : { paymentDate: t("form.payment_date_required") }),
    };
    setErrors(missing);
    if (Object.keys(missing).length === 0) {
      setIsModalOpen(true);
    }
  };

  // Modal return - receives procedures directly
  const handleConfirmSelection = (procedures: Procedure[]) => {
    setSelectedProcedures(procedures);
    setIsModalOpen(false);
    // Clear procedures error when selection made
    if (errors.procedures) {
      setErrors((prev) => ({ ...prev, procedures: undefined }));
    }
    logger.info("Procedures selected for payment", { count: procedures.length });
  };

  // FPM-200 — the form is sent as it is; the backend refuses every invalid field at once.
  const handleCreatePayment = async () => {
    setErrors({});
    setIsSubmitting(true);

    try {
      const result = await createFundPayment(selectedFundId, paymentDate, selectedProcedures);

      if (result.success) {
        setSelectedFundId("");
        setPaymentDate("");
        setSelectedProcedures([]);
        setErrors({});
        return { success: true };
      }
      const fieldKeys = paymentFieldErrorKeys(result.error);
      if (fieldKeys) {
        setErrors(
          Object.fromEntries(Object.entries(fieldKeys).map(([field, key]) => [field, t(key)])),
        );
        return { success: false };
      }
      return { success: false, error: t(formatManualManagementError(result.error).key) };
    } catch (error) {
      logger.error("Exception creating fund payment group", { error });
      return { success: false, error: t("errors.unexpected") };
    } finally {
      setIsSubmitting(false);
    }
  };

  return {
    selectedFundId,
    setSelectedFundId: handleFundChange,
    paymentDate,
    setPaymentDate: handleDateChange,
    errors,
    // selected Fund
    selectedFund,
    selectedProcedures,
    selectedProcedureIds,
    isModalOpen,
    setIsModalOpen,
    isSubmitting,
    fundSelectorLabels,
    selectionSummary,
    hasSelection,
    handleOpenSelection,
    handleConfirmSelection,
    handleCreatePayment,
  };
}
