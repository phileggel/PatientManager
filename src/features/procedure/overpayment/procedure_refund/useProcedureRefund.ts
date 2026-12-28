/**
 * useProcedureRefund — what the procedure window offers about a refund: record one
 * (REF-010), link a negative line to the procedure it takes back (REF-250), or cancel
 * the refund shown (REF-210, REF-256).
 */

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { LinkedRefund, Procedure, ProcedureActions } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import type { ProcedureFormMode } from "../../ui/procedure_form_modal/ProcedureFormModalHeader";
import * as gateway from "../gateway";
import { formatOverpaymentError } from "../shared/presenter";

const TAG = "[useProcedureRefund]";

type OpenWindow = "refund" | "link" | { cancelOf: string } | null;

interface UseProcedureRefundOptions {
  mode: ProcedureFormMode;
  procedure: Procedure | null | undefined;
  /** What may be done with it (REF-010, REF-250), the backend's word. */
  actions: ProcedureActions | undefined;
  isOpen: boolean;
  /** A refund was recorded, linked or cancelled: the procedure is no longer as shown. */
  onDone: () => void;
}

export function useProcedureRefund({
  mode,
  procedure,
  actions,
  isOpen,
  onDone,
}: UseProcedureRefundOptions) {
  const { t } = useTranslation("overpayment");
  const { t: tc } = useTranslation("common");
  const [openWindow, setOpenWindow] = useState<OpenWindow>(null);
  // undefined: not read yet, or not readable; null: the refund is not a linked one.
  const [linkedRefund, setLinkedRefund] = useState<LinkedRefund | null | undefined>(undefined);
  const [readFailed, setReadFailed] = useState(false);
  const [readAttempt, setReadAttempt] = useState(0);
  const isReadAsked = useRef(false);

  const procedureId = procedure?.id;
  const canCancel = mode === "overpaid" || mode === "refund";
  const isShown = mode === "view" || mode === "edit";

  useEffect(() => {
    if (!isOpen) setOpenWindow(null);
  }, [isOpen]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: a new attempt reads again
  useEffect(() => {
    setLinkedRefund(undefined);
    setReadFailed(false);
    if (!isOpen || !canCancel || !procedureId) return;
    // SND-012 — read again on the user's click, a failure is a refusal; read by itself, it is not.
    const say = isReadAsked.current ? toastService.show : toastService.showSilently;
    isReadAsked.current = false;
    let stale = false;
    gateway
      .getLinkedRefund(procedureId)
      .then((result) => {
        if (stale) return;
        if (result.success) {
          setLinkedRefund(result.data);
        } else {
          setReadFailed(true);
          const { key, params } = formatOverpaymentError(result.error);
          say("error", t(key, params));
        }
      })
      .catch((error) => {
        logger.error(`${TAG} Exception reading the linked refund`, { error });
        if (stale) return;
        setReadFailed(true);
        say("error", tc("error.unknown"));
      });
    return () => {
      stale = true;
    };
  }, [isOpen, canCancel, procedureId, readAttempt, t, tc]);

  const openCancel = async () => {
    if (!procedureId) return;
    // A linked refund cannot be told from another: read again before naming what is cancelled.
    if (linkedRefund === undefined) {
      isReadAsked.current = true;
      setReadAttempt((attempt) => attempt + 1);
      return;
    }
    if (linkedRefund) {
      setOpenWindow({ cancelOf: linkedRefund.source_procedure_id });
      return;
    }
    if (mode === "overpaid") {
      setOpenWindow({ cancelOf: procedureId });
      return;
    }
    // Refund procedure — its record gives the source (REF-210)
    try {
      const result = await gateway.getProcedureRefundByRefundProcedure(procedureId);
      if (result.success && result.data) {
        setOpenWindow({ cancelOf: result.data.source_procedure_id });
      } else if (!result.success) {
        const { key, params } = formatOverpaymentError(result.error);
        toastService.show("error", t(key, params));
      } else {
        toastService.show("error", tc("error.unknown"));
      }
    } catch (error) {
      logger.error(`${TAG} Exception resolving the source procedure`, { error });
      toastService.show("error", tc("error.unknown"));
    }
  };

  return {
    canRefund: isShown && actions?.can_refund === true,
    canLink: mode === "view" && actions?.can_link === true,
    canCancel,
    linkedRefund,
    isReading: linkedRefund === undefined && !readFailed,
    openWindow,
    openRefund: () => setOpenWindow("refund"),
    openLink: () => setOpenWindow("link"),
    openCancel,
    closeWindow: () => setOpenWindow(null),
    handleDone: () => {
      setOpenWindow(null);
      onDone();
    },
  };
}

export type ProcedureRefund = ReturnType<typeof useProcedureRefund>;
