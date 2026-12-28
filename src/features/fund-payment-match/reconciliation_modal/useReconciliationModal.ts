/**
 * Hook for ReconciliationModal.
 * Orchestrates the full reconciliation workflow:
 *   1. Extracts and parses the PDF (on mount)
 *   2. Reconciles PDF lines against the database
 *   3. Manages auto-correction state (accepted keys + corrections map)
 *   4. On validate: applies corrections, creates fund payment groups,
 *      then fetches the unreconciled-procedures report for the PDF date range
 *
 * Sources: gateway (Tauri commands), toastService for success feedback
 */

import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  AutoCorrection,
  PdfParseResult,
  ReconcileAndCandidatesResponse,
  UnreconciledReport,
} from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import {
  createFundPaymentWithAutoCorrections,
  extractPdfText,
  getUnreconciledProceduresInRange,
  parsePdfText,
  reconcileAndCreateCandidates,
} from "../gateway";
import {
  buildAutoCorrection,
  buildCorrectionKey,
  buildNotFoundCorrection,
  buildNotFoundKey,
  buildRefundLinkKey,
  comparedProcedure,
  openDifferences,
} from "../shared/correctionPresenter";
import type { ReconciliationErrorState } from "../shared/errorPresenter";
import { toReadingWarnings } from "../shared/readingWarningsPresenter";
import { hasRefundSource } from "../shared/refundSourcePresenter";

export function useReconciliationModal(filePath: string, onClose: () => void) {
  const { t } = useTranslation("fund-payment-match");

  const [parsedData, setParsedData] = useState<PdfParseResult | null>(null);
  const [reconciliationData, setReconciliationData] =
    useState<ReconcileAndCandidatesResponse | null>(null);
  const [alreadyImported, setAlreadyImported] = useState(false);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<ReconciliationErrorState | null>(null);

  const [acceptedKeys, setAcceptedKeys] = useState<Set<string>>(new Set());
  const [autoCorrections, setAutoCorrections] = useState<Map<string, AutoCorrection>>(new Map());
  const [resolvedCount, setResolvedCount] = useState(0);
  const [unresolvedGroupCount, setUnresolvedGroupCount] = useState(0);
  const [isValidating, setIsValidating] = useState(false);
  const [validationError, setValidationError] = useState<ReconciliationErrorState | null>(null);

  const [unreconciledReport, setUnreconciledReport] = useState<UnreconciledReport | null>(null);
  const [reportDateRange, setReportDateRange] = useState<{ start: string; end: string } | null>(
    null,
  );

  // Load and reconcile PDF on mount
  useEffect(() => {
    async function loadAndReconcilePdf() {
      try {
        setIsLoading(true);
        setError(null);
        const textResult = await extractPdfText(filePath);
        if (!textResult.success) {
          soundService.play("refused");
          setError({ kind: "typed", error: textResult.error });
          return;
        }
        const parsed = await parsePdfText(textResult.data);
        setParsedData(parsed);
        const reconResult = await reconcileAndCreateCandidates(parsed);
        if (!reconResult.success) {
          soundService.play("refused");
          setError({ kind: "typed", error: reconResult.error });
          return;
        }
        if (reconResult.data.already_imported) {
          soundService.play("refused");
          setAlreadyImported(true);
        } else {
          setReconciliationData(reconResult.data);
        }
      } catch (err) {
        logger.error("[useReconciliationModal] Failed to load or reconcile PDF", { err });
        soundService.play("refused");
        setError({ kind: "unexpected" });
      } finally {
        setIsLoading(false);
      }
    }
    loadAndReconcilePdf();
  }, [filePath]);

  const totalAnomalies = reconciliationData?.issue_count ?? 0;
  const blockingCount = reconciliationData?.blocking_issue_count ?? 0;

  // FPA-072 — a statement whose every group was left out has nothing to validate.
  const canValidate =
    reconciliationData !== null &&
    reconciliationData.candidates.length > 0 &&
    resolvedCount === totalAnomalies;

  const handleAcceptCorrection = useCallback((key: string, correction: AutoCorrection) => {
    setAcceptedKeys((prev) => new Set(prev).add(key));
    setAutoCorrections((prev) => new Map(prev).set(key, correction));
  }, []);

  // PDM-034 — an amount typed below the billed one is held, not accepted, until the user's choice.
  const handleStageCorrection = useCallback((key: string, correction: AutoCorrection) => {
    setAcceptedKeys((prev) => {
      const next = new Set(prev);
      next.delete(key);
      return next;
    });
    setAutoCorrections((prev) => new Map(prev).set(key, correction));
  }, []);

  // PDM-062 — un-handle: drop all staged corrections for an issue so it returns
  // to its unresolved, editable state. Nothing is persisted until handleValidate,
  // so this is a pure in-memory revert with no backend round-trip.
  const handleUnacceptCorrection = useCallback((keys: string[]) => {
    setAcceptedKeys((prev) => {
      const next = new Set(prev);
      for (const key of keys) next.delete(key);
      return next;
    });
    setAutoCorrections((prev) => {
      const next = new Map(prev);
      for (const key of keys) next.delete(key);
      return next;
    });
  }, []);

  const handleReportResolvedCount = useCallback((count: number) => {
    setResolvedCount(count);
  }, []);

  const handleReportUnresolvedGroupCount = useCallback((count: number) => {
    setUnresolvedGroupCount(count);
  }, []);

  const handleAutoCorrectAll = useCallback(() => {
    if (!reconciliationData) return;

    const newAcceptedKeys = new Set(acceptedKeys);
    const newAutoCorrections = new Map(autoCorrections);

    for (const match of reconciliationData.reconciliation.matches) {
      const compared = comparedProcedure(match, newAcceptedKeys);
      if (compared) {
        // Each difference left, of a procedure found or of a link being settled (PDM-064);
        // a disputed amount takes no correction (FPA-211).
        for (const anomaly of openDifferences(compared, newAcceptedKeys)) {
          const key = buildCorrectionKey(anomaly, compared.procedure_id);
          newAcceptedKeys.add(key);
          newAutoCorrections.set(key, buildAutoCorrection(anomaly, match.data.pdf_line, compared));
        }
      } else if (match.type === "NotFoundIssue") {
        const key = buildNotFoundKey(match.data.pdf_line);
        // PDM-064 — a negative line with a source to offer is the user's choice.
        const isLeftToUser =
          newAcceptedKeys.has(buildRefundLinkKey(match.data.pdf_line)) ||
          hasRefundSource(match.data, newAutoCorrections);
        if (!newAcceptedKeys.has(key) && !isLeftToUser) {
          newAcceptedKeys.add(key);
          newAutoCorrections.set(key, buildNotFoundCorrection(match.data.pdf_line));
        }
      }
    }

    setAcceptedKeys(newAcceptedKeys);
    setAutoCorrections(newAutoCorrections);
  }, [reconciliationData, acceptedKeys, autoCorrections]);

  const handleValidate = useCallback(async () => {
    if (!reconciliationData) return;
    try {
      setIsValidating(true);
      const createResult = await createFundPaymentWithAutoCorrections({
        candidates: reconciliationData.candidates,
        // An amount typed with no choice made is held, not accepted (PDM-034): never sent.
        auto_corrections: Array.from(autoCorrections)
          .filter(([key]) => acceptedKeys.has(key))
          .map(([, correction]) => correction),
      });
      if (!createResult.success) {
        soundService.play("refused");
        setValidationError({ kind: "typed", error: createResult.error });
        return;
      }
      const dateRange = reconciliationData.pdf_date_range;
      if (dateRange) {
        setReportDateRange(dateRange);
        // SND-013 — recorded, but its report not read: the refusal's sound is the only one.
        toastService.showSilently("success", t("modal.footer.validate_success"));
        const proceduresResult = await getUnreconciledProceduresInRange(
          dateRange.start,
          dateRange.end,
        );
        if (!proceduresResult.success) {
          soundService.play("refused");
          setValidationError({ kind: "typed", error: proceduresResult.error });
          return;
        }
        soundService.play("saved");
        setUnreconciledReport(proceduresResult.data);
      } else {
        toastService.show("success", t("modal.footer.validate_success"));
        onClose();
      }
    } catch (err) {
      logger.error("[useReconciliationModal] Validation failed", { err });
      soundService.play("refused");
      setValidationError({ kind: "unexpected" });
    } finally {
      setIsValidating(false);
    }
  }, [reconciliationData, acceptedKeys, autoCorrections, onClose, t]);

  // FPA-020, FPA-031 — what of the statement could not be read (#662).
  const readingWarnings = useMemo(() => toReadingWarnings(parsedData), [parsedData]);

  return {
    reconciliationData,
    readingWarnings,
    alreadyImported,
    isLoading,
    error,
    acceptedKeys,
    autoCorrections,
    resolvedCount,
    totalAnomalies,
    blockingCount,
    isValidating,
    validationError,
    unreconciledReport,
    reportDateRange,
    canValidate,
    handleAcceptCorrection,
    handleStageCorrection,
    handleUnacceptCorrection,
    handleReportResolvedCount,
    handleReportUnresolvedGroupCount,
    handleAutoCorrectAll,
    handleValidate,
    unresolvedGroupCount,
  };
}
