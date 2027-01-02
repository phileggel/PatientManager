/**
 * ReconciliationModal - PDF reconciliation workflow.
 *
 * Single-view modal (no tabs): focuses entirely on anomaly review.
 * After validation: switches to UnreconciledReportView for the PDF date range.
 * Logic: useReconciliationModal (PDF extraction, reconciliation, corrections, validate).
 */

import { CircleCheck, FileText, LoaderCircle, X } from "lucide-react";
import { useEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { ErrorNotice, MessageRoom } from "@/ui/components";
import { Button } from "@/ui/components/button";
import { IconButton } from "@/ui/components/button/IconButton";
import { ModalContainer } from "@/ui/components/modal/ModalContainer";
import { ReconciliationResultsView } from "../reconciliation_results/ReconciliationResults";
import {
  presentReconciliationErrorState,
  type ReconciliationErrorState,
} from "../shared/errorPresenter";
import { buildFundIdToLabel } from "../shared/reportPresenter";
import { UnreconciledReportView } from "../unreconciled_report/UnreconciledReport";
import { PdfGroupsNotice } from "./PdfGroupsNotice";
import { ReadingWarningsNotice } from "./ReadingWarningsNotice";
import { useReconciliationModal } from "./useReconciliationModal";
import { useReportGeneration } from "./useReportGeneration";

interface ReconciliationModalProps {
  filePath: string;
  onClose: () => void;
}

export function ReconciliationModal({ filePath, onClose }: ReconciliationModalProps) {
  const { t } = useTranslation("fund-payment-match");

  useEffect(() => {
    logger.info("[ReconciliationModal] Component mounted");
  }, []);

  const {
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
  } = useReconciliationModal(filePath, onClose);

  const isReportStep = unreconciledReport !== null && reportDateRange !== null;

  // F27 Layer 4 — translate the typed error states at render time.
  const translateError = (state: ReconciliationErrorState): string => {
    const { key, params } = presentReconciliationErrorState(state);
    return t(key, params);
  };
  const errorMessage = error ? translateError(error) : null;
  const validationErrorMessage = validationError ? translateError(validationError) : null;

  const leftOutCount = reconciliationData?.left_out_groups.length ?? 0;
  const importedCount = reconciliationData?.already_imported_groups.length ?? 0;
  const unreadCount = reconciliationData?.unread_groups.length ?? 0;
  const hasLinesToReview = (reconciliationData?.candidates.length ?? 0) > 0;

  const funds = useCacheStore((state) => state.funds);
  const fundIdToLabel = useMemo(() => buildFundIdToLabel(funds), [funds]);

  const { handleReport, isGenerating } = useReportGeneration({
    filePath,
    reportDateRange,
    unreconciledReport,
    autoCorrections,
    reconciliationData,
    fundIdToLabel,
    readingWarnings,
  });

  return (
    <ModalContainer
      id="reconciliation-modal"
      isOpen={true}
      onClose={onClose}
      maxWidth="max-w-4xl"
      fixedHeight
      titleId="reconciliation-modal-title"
    >
      {/* Header — hidden when printing (R31) */}
      <div className="flex items-center justify-between px-6 py-4 border-b border-m3-outline/20 shrink-0 print:hidden">
        <div>
          <h2
            id="reconciliation-modal-title"
            className="text-base font-semibold text-m3-on-surface"
          >
            {t("modal.title")}
          </h2>
          <p className="text-xs text-m3-on-surface-variant mt-0.5">
            {t("modal.subtitle", { name: filePath.split(/[\\/]/).pop() ?? filePath })}
          </p>
        </div>
        <div className="flex items-center gap-2">
          {/* FPR-010: Report button — only shown during report step.
              FPR-014: errors surface as a toast from `useReportGeneration`. */}
          {isReportStep && (
            <Button
              id="reconciliation-modal-report"
              variant="secondary"
              loading={isGenerating}
              onClick={handleReport}
            >
              <FileText size={16} className="mr-1.5" />
              {t("modal.header.report")}
            </Button>
          )}
          <IconButton
            id="reconciliation-modal-close"
            icon={<X size={20} />}
            variant="ghost"
            shape="round"
            aria-label={t("modal.header.close")}
            onClick={onClose}
          />
        </div>
      </div>

      {/* Content */}
      {isReportStep ? (
        <div className="min-h-0 flex-auto overflow-y-auto p-6 print:overflow-visible">
          <UnreconciledReportView
            procedures={unreconciledReport.procedures}
            startDate={reportDateRange.start}
            endDate={reportDateRange.end}
            onClose={onClose}
          />
        </div>
      ) : (
        <>
          <div className="min-h-0 flex-auto overflow-y-auto px-6 py-5">
            {isLoading ? (
              <div className="flex flex-col items-center justify-center gap-3 py-20 text-m3-on-surface-variant">
                <LoaderCircle size={32} className="animate-spin text-m3-primary" />
                <p className="text-sm">{t("modal.loading.content")}</p>
              </div>
            ) : error ? (
              <ErrorNotice id="reconciliation-modal-error">{errorMessage}</ErrorNotice>
            ) : alreadyImported ? (
              <output
                id="reconciliation-modal-already-imported"
                className="flex flex-col items-center justify-center gap-3 py-20 text-m3-on-surface-variant"
              >
                <CircleCheck size={40} className="text-m3-primary" />
                <h3 className="text-base font-semibold text-m3-on-surface">
                  {t("modal.already_imported.title")}
                </h3>
                <p className="text-sm text-center max-w-md">{t("modal.already_imported.body")}</p>
              </output>
            ) : reconciliationData ? (
              <>
                <ReadingWarningsNotice warnings={readingWarnings} />
                <PdfGroupsNotice
                  id="reconciliation-modal-unread-groups"
                  title={t("modal.unread_groups.title", { count: unreadCount })}
                  body={t("modal.unread_groups.body", { count: unreadCount })}
                  groups={reconciliationData.unread_groups}
                />
                <PdfGroupsNotice
                  id="reconciliation-modal-left-out-groups"
                  title={t("modal.left_out_groups.title", { count: leftOutCount })}
                  body={t("modal.left_out_groups.body", { count: leftOutCount })}
                  groups={reconciliationData.left_out_groups}
                />
                <PdfGroupsNotice
                  id="reconciliation-modal-already-imported-groups"
                  title={t("modal.already_imported_groups.title", { count: importedCount })}
                  body={t(
                    hasLinesToReview
                      ? "modal.already_imported_groups.body"
                      : "modal.already_imported_groups.body_alone",
                    { count: importedCount },
                  )}
                  groups={reconciliationData.already_imported_groups}
                />
                {/* FPA-054, FPA-072 — the notices alone: nothing to review or validate. */}
                {hasLinesToReview && (
                  <ReconciliationResultsView
                    result={reconciliationData.reconciliation}
                    recap={reconciliationData.recap}
                    acceptedKeys={acceptedKeys}
                    autoCorrections={autoCorrections}
                    onAcceptCorrection={handleAcceptCorrection}
                    onStageCorrection={handleStageCorrection}
                    onUnacceptCorrection={handleUnacceptCorrection}
                    onReportResolvedCount={handleReportResolvedCount}
                    onReportUnresolvedGroupCount={handleReportUnresolvedGroupCount}
                  />
                )}
              </>
            ) : null}
          </div>

          <MessageRoom />

          {/* Footer */}
          {!isLoading && !error && alreadyImported && (
            <div className="shrink-0 border-t border-m3-outline/20 bg-m3-surface-container-low px-6 py-4">
              <div className="flex items-center justify-end">
                <Button
                  id="reconciliation-modal-already-imported-close"
                  variant="primary"
                  onClick={onClose}
                >
                  {t("modal.footer.cancel")}
                </Button>
              </div>
            </div>
          )}

          {!isLoading && !error && reconciliationData && (
            <div className="shrink-0 border-t border-m3-outline/20 bg-m3-surface-container-low px-6 py-4">
              {validationErrorMessage && (
                <ErrorNotice
                  id="reconciliation-modal-validation-error"
                  variant="text"
                  className="mb-3"
                >
                  {validationErrorMessage}
                </ErrorNotice>
              )}
              <div className="flex items-center justify-between gap-3">
                <Button id="reconciliation-modal-cancel" variant="ghost" onClick={onClose}>
                  {t("modal.footer.cancel")}
                </Button>
                <div className="flex items-center gap-3">
                  {blockingCount === 0 &&
                    unresolvedGroupCount === 0 &&
                    resolvedCount < totalAnomalies && (
                      <Button
                        id="reconciliation-modal-auto-correct-all"
                        variant="secondary"
                        onClick={handleAutoCorrectAll}
                      >
                        {t("modal.footer.auto_correct")}
                      </Button>
                    )}
                  {/* PDM-060 — explicit batch apply; enabled once every anomaly is resolved. */}
                  <Button
                    id="reconciliation-modal-validate"
                    variant="primary"
                    loading={isValidating}
                    disabled={!canValidate}
                    onClick={handleValidate}
                  >
                    {t("modal.footer.validate")}
                  </Button>
                </div>
              </div>
            </div>
          )}
        </>
      )}
    </ModalContainer>
  );
}
