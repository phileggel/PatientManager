/**
 * useRecordOverpaymentModal — state and submission for the Record Overpayment flow.
 *
 * REF-045, REF-046: the form is sent as it is, first checked (nothing written), then
 * recorded; every refusal shows under its field, cleared once that field is edited.
 * REF-070: the account is pre-filled with the only one, or with the account of the
 * source's original transfer when several exist and it resolves.
 */

import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { OverpaymentError, Procedure, RefundSource } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import {
  formatOverpaymentError,
  type RefundField,
  type RefundFieldErrors,
  refundFieldErrorKeys,
} from "../shared/presenter";

const TAG = "[useRecordOverpaymentModal]";

/** Today in the user's time zone, as the backend judges REF-030 (`YYYY-MM-DD`). */
function localToday(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

interface UseRecordOverpaymentModalOptions {
  sourceProcedure: Procedure;
  onSuccess: () => void;
  onClose: () => void;
}

export function useRecordOverpaymentModal({
  sourceProcedure,
  onSuccess,
  onClose,
}: UseRecordOverpaymentModalOptions) {
  const { t } = useTranslation("overpayment");
  const { t: tc } = useTranslation("common");

  const bankAccounts = useCacheStore((state) => state.bankAccounts);

  const today = localToday();

  const [refundDate, setRefundDate] = useState(today);
  const [transferType, setTransferType] = useState("");
  const [bankAccountId, setBankAccountId] = useState("");
  const [reason, setReason] = useState("");
  const [source, setSource] = useState<RefundSource | null>(null);
  const [loading, setLoading] = useState(false);
  const [fieldErrors, setFieldErrors] = useState<RefundFieldErrors>({});

  const [showConfirmation, setShowConfirmation] = useState(false);

  // REF-045 — each field's setter also clears its refusal; stable across renders.
  const setters = useMemo(() => {
    const edited = (field: RefundField, set: (value: string) => void) => (value: string) => {
      set(value);
      setFieldErrors((prev) => ({ ...prev, [field]: undefined }));
    };
    return {
      setRefundDate: edited("refundDate", setRefundDate),
      setTransferType: edited("transferType", setTransferType),
      setBankAccountId: edited("bankAccountId", setBankAccountId),
      setReason: edited("reason", setReason),
    };
  }, []);

  // What the refund takes back (REF-020) and the source's original account (REF-075).
  useEffect(() => {
    let stale = false;
    gateway
      .getRefundSource(sourceProcedure.id)
      .then((result) => {
        if (stale) return;
        if (!result.success) {
          const { key, params } = formatOverpaymentError(result.error);
          toastService.show("error", t(key, params));
          return;
        }
        setSource(result.data);
      })
      .catch((error) => {
        logger.error(`${TAG} Exception reading the refund's source`, { error });
        if (stale) return;
        toastService.show("error", error instanceof Error ? error.message : tc("error.unknown"));
      });
    return () => {
      stale = true;
    };
  }, [sourceProcedure.id, t, tc]);

  // REF-070: the only account, or the source's original one; a choice already made stays.
  useEffect(() => {
    const accountId =
      bankAccounts.length === 1 ? bankAccounts[0]?.id : (source?.bank_account_id ?? undefined);
    if (accountId && bankAccounts.some((account) => account.id === accountId)) {
      setBankAccountId((current) => current || accountId);
    }
  }, [bankAccounts, source]);

  const request = useMemo(
    () => ({
      source_procedure_id: sourceProcedure.id,
      refund_date: refundDate,
      transfer_type: transferType,
      bank_account_id: bankAccountId,
      reason: reason || null,
    }),
    [sourceProcedure.id, refundDate, transferType, bankAccountId, reason],
  );

  /** A refusal under its fields, as a toast when it names none. */
  const showRefusal = useCallback(
    (error: OverpaymentError) => {
      const keys = refundFieldErrorKeys(error);
      if (keys) {
        setFieldErrors(Object.fromEntries(Object.entries(keys).map(([f, key]) => [f, t(key)])));
        return;
      }
      const { key, params } = formatOverpaymentError(error);
      toastService.show("error", t(key, params));
    },
    [t],
  );

  // REF-046 — the first step checks the form; nothing is written.
  const handleSubmit = useCallback(async () => {
    setFieldErrors({});
    setLoading(true);
    try {
      const result = await gateway.checkOverpayment(request);
      if (result.success) {
        setShowConfirmation(true);
      } else {
        showRefusal(result.error);
      }
    } catch (error) {
      logger.error(`${TAG} Exception checking overpayment`, { error });
      toastService.show("error", error instanceof Error ? error.message : tc("error.unknown"));
    } finally {
      setLoading(false);
    }
  }, [request, showRefusal, tc]);

  const handleConfirm = useCallback(async () => {
    setLoading(true);
    try {
      const result = await gateway.createOverpayment(request);

      if (result.success) {
        toastService.show("success", t("success.created"));
        onSuccess();
        onClose();
      } else {
        // REF-045 — refused again: back to the details, each refusal under its field.
        showRefusal(result.error);
      }
    } catch (error) {
      logger.error(`${TAG} Exception creating overpayment`, { error });
      toastService.show("error", error instanceof Error ? error.message : tc("error.unknown"));
    } finally {
      setLoading(false);
      setShowConfirmation(false);
    }
  }, [request, showRefusal, t, tc, onSuccess, onClose]);

  const handleCancelConfirmation = useCallback(() => {
    setShowConfirmation(false);
  }, []);

  return {
    refundAmount: source?.refund_amount ?? null,
    bankAccounts,
    refundDate,
    setRefundDate: setters.setRefundDate,
    transferType,
    setTransferType: setters.setTransferType,
    bankAccountId,
    setBankAccountId: setters.setBankAccountId,
    reason,
    setReason: setters.setReason,
    loading,
    fieldErrors,
    showConfirmation,
    handleSubmit,
    handleConfirm,
    handleCancelConfirmation,
  };
}
