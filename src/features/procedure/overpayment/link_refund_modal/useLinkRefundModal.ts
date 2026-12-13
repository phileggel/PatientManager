/** useLinkRefundModal — the sources of a negative line and the link to one of them (REF-250). */

import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { RefundSourceList } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import { formatOverpaymentError } from "../shared/presenter";

const TAG = "[useLinkRefundModal]";

interface UseLinkRefundModalOptions {
  refundProcedureId: string;
  onSuccess: () => void;
}

export function useLinkRefundModal({ refundProcedureId, onSuccess }: UseLinkRefundModalOptions) {
  const { t } = useTranslation("overpayment");
  const { t: tc } = useTranslation("common");
  const [sources, setSources] = useState<RefundSourceList | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [linkingId, setLinkingId] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    setSources(null);
    setLoadFailed(false);
    gateway
      .getRefundSources(refundProcedureId)
      .then((result) => {
        if (stale) return;
        if (result.success) setSources(result.data);
        else setLoadFailed(true);
      })
      .catch((error) => {
        logger.error(`${TAG} Exception reading the sources`, { error });
        if (!stale) setLoadFailed(true);
      });
    return () => {
      stale = true;
    };
  }, [refundProcedureId]);

  const handleLink = useCallback(
    async (sourceProcedureId: string) => {
      setLinkingId(sourceProcedureId);
      try {
        const result = await gateway.linkRefund({
          source_procedure_id: sourceProcedureId,
          refund_procedure_id: refundProcedureId,
        });
        if (result.success) {
          toastService.show("success", t("success.linked"));
          onSuccess();
        } else {
          const { key, params } = formatOverpaymentError(result.error);
          toastService.show("error", t(key, params));
        }
      } catch (error) {
        logger.error(`${TAG} Exception linking`, { error });
        toastService.show("error", error instanceof Error ? error.message : tc("error.unknown"));
      } finally {
        setLinkingId(null);
      }
    },
    [refundProcedureId, onSuccess, t, tc],
  );

  return { sources, loadFailed, linkingId, handleLink };
}
