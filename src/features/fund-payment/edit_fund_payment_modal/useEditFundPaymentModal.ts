/**
 * useEditFundPaymentModal - Logic for editing a fund payment group
 *
 * Data sources:
 * - gateway: getFundPaymentGroupEditData (server-classified procedures)
 * - gateway: getFundPaymentGroupTotalWith (total of the selection)
 * - gateway: updatePaymentGroupWithProcedures (submit)
 * - appStore: funds (fund display), patients (patient name resolution)
 */

import { type FormEvent, useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { FundPaymentGroup, Procedure } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import {
  getFundPaymentGroupEditData,
  getFundPaymentGroupTotalWith,
  updatePaymentGroupWithProcedures,
} from "../gateway";
import {
  formatManualManagementError,
  type PaymentFieldErrors,
  paymentFieldErrorKeys,
} from "../shared/errorPresenter";
import { FundPaymentPresenter } from "../shared/presenter";

export function useEditFundPaymentModal(payment: FundPaymentGroup | null, onClose: () => void) {
  const { t } = useTranslation("fund-payment");

  const funds = useCacheStore((state) => state.funds);
  const patients = useCacheStore((state) => state.patients);

  // Extract primitives to use as stable deps (avoids infinite loops with object identity)
  const paymentId = payment?.id ?? null;
  const paymentFundId = payment?.fund_id ?? null;
  const paymentInitialDate = payment?.payment_date ?? "";
  const paymentTotal = payment?.total_amount ?? 0;

  const [paymentDate, setPaymentDate] = useState(paymentInitialDate);
  const [currentProcedures, setCurrentProcedures] = useState<Procedure[]>([]);
  // Available procedures for the add-modal (R19): Created, same fund, date <= payment_date
  const [availableProcedures, setAvailableProcedures] = useState<Procedure[]>([]);
  // Procedures added via SelectProcedureModal during this edit session
  const [addedProcedures, setAddedProcedures] = useState<Procedure[]>([]);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [totalAmount, setTotalAmount] = useState(paymentTotal);
  const [loading, setLoading] = useState(false);
  const [isSelectModalOpen, setIsSelectModalOpen] = useState(false);
  // FPM-300A — the translated refusal under each field, cleared once that field is edited.
  const [errors, setErrors] = useState<PaymentFieldErrors>({});

  const editPaymentDate = useCallback((value: string) => {
    setPaymentDate(value);
    setErrors((prev) => ({ ...prev, paymentDate: undefined }));
  }, []);

  const selectedFund = useMemo(() => {
    const fund = funds.find((f) => f.id === paymentFundId);
    return FundPaymentPresenter.toDisplayData(fund);
  }, [funds, paymentFundId]);

  // All procedures eligible for submit = current + newly added
  const allProcedures = useMemo(
    () => [...currentProcedures, ...addedProcedures],
    [currentProcedures, addedProcedures],
  );

  // Load edit data (classified server-side) when payment changes
  useEffect(() => {
    if (!paymentId) return;
    // The payment before leaves nothing, and its late answer is ignored (#1159).
    let left = false;
    setPaymentDate(paymentInitialDate);
    setErrors({});
    setCurrentProcedures([]);
    setAvailableProcedures([]);
    setAddedProcedures([]);
    setSelectedIds(new Set());
    setTotalAmount(paymentTotal);
    const load = async () => {
      setLoading(true);
      try {
        const result = await getFundPaymentGroupEditData(paymentId);
        if (left) return;
        if (result.success) {
          setCurrentProcedures(result.data.current_procedures);
          setAvailableProcedures(result.data.available_procedures);
          setSelectedIds(new Set(result.data.current_procedures.map((p) => p.id)));
        } else {
          toastService.showSilently("error", t(formatManualManagementError(result.error).key));
        }
      } catch (error) {
        logger.error("[useEditFundPaymentModal] Failed to fetch edit data", { error });
        if (!left) toastService.showSilently("error", t("edit.error_load_details"));
      } finally {
        if (!left) setLoading(false);
      }
    };

    load();
    return () => {
      left = true;
    };
  }, [paymentId, paymentInitialDate, paymentTotal, t]);

  // FPM-560 — the total the group will have, asked again at each change of the selection.
  const isLoaded = currentProcedures.length > 0;
  useEffect(() => {
    if (!paymentId || !isLoaded) return;
    let changed = false;
    const refresh = async () => {
      try {
        const result = await getFundPaymentGroupTotalWith(paymentId, [...selectedIds]);
        if (changed) return;
        if (result.success) {
          setTotalAmount(result.data);
        } else {
          toastService.showSilently("error", t(formatManualManagementError(result.error).key));
        }
      } catch (error) {
        logger.error("[useEditFundPaymentModal] Failed to compute the total", { error });
        if (!changed) toastService.showSilently("error", t("edit.error_unknown"));
      }
    };

    refresh();
    return () => {
      changed = true;
    };
  }, [paymentId, isLoaded, selectedIds, t]);

  const toggleId = useCallback((id: string) => {
    setErrors((prev) => ({ ...prev, procedures: undefined }));
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }, []);

  const openSelectModal = useCallback(() => setIsSelectModalOpen(true), []);
  const closeSelectModal = useCallback(() => setIsSelectModalOpen(false), []);

  // Called when user confirms selection in SelectProcedureModal
  const handleProceduresAdded = useCallback(
    (procedures: Procedure[]) => {
      // Deduplicate against both already-added and current procedures
      const existingIds = new Set([
        ...addedProcedures.map((p) => p.id),
        ...currentProcedures.map((p) => p.id),
      ]);
      const newOnes = procedures.filter((p) => !existingIds.has(p.id));
      setErrors((prev) => ({ ...prev, procedures: undefined }));
      setAddedProcedures((prev) => [...prev, ...newOnes]);
      setSelectedIds((prev) => {
        const next = new Set(prev);
        // One already listed but unticked is ticked again (#1159).
        for (const p of procedures) next.add(p.id);
        return next;
      });
      setIsSelectModalOpen(false);
    },
    [currentProcedures, addedProcedures],
  );

  const getPatientName = useCallback(
    (patientId: string): string => {
      const patient = patients.find((p) => p.id === patientId);
      return patient?.name || patientId;
    },
    [patients],
  );

  const handleSubmit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      if (!paymentId) return;
      setErrors({});

      const selectedProcedures = allProcedures.filter((p) => selectedIds.has(p.id));

      logger.debug("[useEditFundPaymentModal] Submitting update", {
        paymentId,
        paymentDate,
        selectedCount: selectedProcedures.length,
      });

      setLoading(true);
      try {
        const result = await updatePaymentGroupWithProcedures(
          paymentId,
          paymentDate,
          selectedProcedures,
        );

        if (result.success) {
          // FPM-300B — an edit that changes nothing closes with no message.
          if (result.data.outcome === "Updated") {
            toastService.show("success", t("edit.success"));
          }
          onClose();
          return;
        }
        // FPM-300A — the form is sent as it is; each refusal shows under its field.
        const fieldKeys = paymentFieldErrorKeys(result.error);
        if (fieldKeys) {
          soundService.play("refused");
          setErrors(
            Object.fromEntries(Object.entries(fieldKeys).map(([field, key]) => [field, t(key)])),
          );
        } else {
          toastService.show("error", t(formatManualManagementError(result.error).key));
        }
      } catch (error) {
        logger.error("[useEditFundPaymentModal] Error updating payment group", { error });
        toastService.show("error", t("edit.error_unknown"));
      } finally {
        setLoading(false);
      }
    },
    [paymentDate, selectedIds, allProcedures, paymentId, onClose, t],
  );

  // Procedures available to add = loaded pool minus already selected
  const proceduresForModal = useMemo(
    () => availableProcedures.filter((p) => !selectedIds.has(p.id)),
    [availableProcedures, selectedIds],
  );

  return {
    paymentDate,
    setPaymentDate: editPaymentDate,
    errors,
    // FPM-510 — the group's procedures and those just added, all listed (#622).
    listedProcedures: allProcedures,
    proceduresForModal,
    selectedIds,
    loading,
    selectedFund,
    totalAmount,
    isSelectModalOpen,
    toggleId,
    openSelectModal,
    closeSelectModal,
    handleProceduresAdded,
    getPatientName,
    handleSubmit,
  };
}
