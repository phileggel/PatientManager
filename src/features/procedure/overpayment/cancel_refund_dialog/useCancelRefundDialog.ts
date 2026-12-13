/**
 * useCancelRefundDialog — manages the cancel refund confirmation flow (REF-210).
 */

import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import { formatOverpaymentError } from "../shared/presenter";

const TAG = "[useCancelRefundDialog]";

interface UseCancelRefundDialogOptions {
  sourceProcedureId: string;
  /** A linked refund (REF-256): the link alone is cancelled. */
  isLink: boolean;
  onSuccess: () => void;
  onClose: () => void;
}

export function useCancelRefundDialog({
  sourceProcedureId,
  isLink,
  onSuccess,
  onClose,
}: UseCancelRefundDialogOptions) {
  const { t } = useTranslation("overpayment");
  const { t: tc } = useTranslation("common");
  const [loading, setLoading] = useState(false);

  const handleConfirm = useCallback(async () => {
    setLoading(true);
    try {
      const result = await gateway.cancelOverpayment({ source_procedure_id: sourceProcedureId });
      if (result.success) {
        toastService.show("success", t(isLink ? "success.unlinked" : "success.cancelled"));
        onSuccess();
        onClose();
      } else {
        logger.error(`${TAG} Failed to cancel overpayment`, { error: result.error });
        const { key, params } = formatOverpaymentError(result.error);
        toastService.show("error", t(key, params));
      }
    } catch (error) {
      logger.error(`${TAG} Exception cancelling overpayment`, { error });
      toastService.show("error", error instanceof Error ? error.message : tc("error.unknown"));
    } finally {
      setLoading(false);
    }
  }, [sourceProcedureId, isLink, t, tc, onSuccess, onClose]);

  return { loading, handleConfirm };
}
