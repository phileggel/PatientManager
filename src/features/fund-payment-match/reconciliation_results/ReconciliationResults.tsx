/**
 * ReconciliationResults - Step-by-step anomaly review with M3 design.
 *
 * Displays one issue at a time with ← → navigation.
 * Issues follow the order of PDM-040: TooMany first, then the PDF's.
 * Resolved count tracked by useReconciliationResults and reported via onReportResolvedCount.
 */

import { ArrowLeft, ArrowRight, Check, Undo2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AutoCorrection, ReconciliationResult } from "@/bindings";
import { logger } from "@/infra/logger";
import { Tag } from "@/ui/components/tag/Tag";
import {
  buildAutoCorrection,
  buildCorrectionKey,
  buildDisputeKey,
  buildNotFoundCorrection,
  buildNotFoundKey,
  correctionKeysForMatch,
} from "../shared/correctionPresenter";
import { offeredNearbyCandidates } from "../shared/nearbyCandidatePresenter";
import { hasRefundSource, offeredRefundSources } from "../shared/refundSourcePresenter";
import { GroupMatchCard } from "./cards/GroupMatchCard";
import { NotFoundCard } from "./cards/NotFoundCard";
import { SingleMatchCard } from "./cards/SingleMatchCard";
import { TooManyCard } from "./cards/TooManyCard";
import { useReconciliationResults } from "./useReconciliationResults";

interface ReconciliationResultsProps {
  result: ReconciliationResult;
  acceptedKeys: Set<string>;
  autoCorrections: Map<string, AutoCorrection>;
  onAcceptCorrection: (key: string, correction: AutoCorrection) => void;
  onStageCorrection: (key: string, correction: AutoCorrection) => void;
  onUnacceptCorrection: (keys: string[]) => void;
  onReportResolvedCount?: (count: number) => void;
  onReportUnresolvedGroupCount?: (count: number) => void;
}

export function ReconciliationResultsView({
  result,
  acceptedKeys,
  autoCorrections,
  onAcceptCorrection,
  onStageCorrection,
  onUnacceptCorrection,
  onReportResolvedCount,
  onReportUnresolvedGroupCount,
}: ReconciliationResultsProps) {
  const { t } = useTranslation("fund-payment-match");

  useEffect(() => {
    logger.info("[ReconciliationResults] Component mounted");
  }, []);

  const {
    sortedIssues,
    currentIndex,
    currentIssue,
    goNext,
    goPrev,
    goTo,
    isResolved,
    resolvedCount,
    blockingCount,
    unreadAmounts,
    markAmountUnread,
  } = useReconciliationResults(
    result,
    acceptedKeys,
    autoCorrections,
    onReportResolvedCount,
    onReportUnresolvedGroupCount,
  );

  // Whether the current card has its split editor (PDM-070) or a confirmation open,
  // reported by the card.
  const [cardBusy, setCardBusy] = useState(false);

  // Enter key = primary action on current card. A focused field or button keeps
  // its own Enter, and what the card has open owns it.
  useEffect(() => {
    function handleKeyDown(e: KeyboardEvent) {
      if (e.key !== "Enter") return;
      const tag = (e.target as HTMLElement).tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "BUTTON") return;
      if (cardBusy) return;
      e.preventDefault();
      if (!currentIssue || isResolved(currentIssue)) {
        goNext();
        return;
      }
      if (currentIssue.type === "NotFoundIssue") {
        if (hasRefundSource(currentIssue.data, autoCorrections)) return; // PDM-053
        const key = buildNotFoundKey(currentIssue.data.pdf_line);
        onAcceptCorrection(key, buildNotFoundCorrection(currentIssue.data.pdf_line));
      } else if (currentIssue.type === "SingleMatchIssue") {
        const { pdf_line, db_match } = currentIssue.data;
        const firstUnresolved = db_match.anomalies.find((a) => {
          if (a === "AmountMismatch")
            return (
              !acceptedKeys.has(buildCorrectionKey(a, db_match.procedure_id)) &&
              !acceptedKeys.has(buildDisputeKey(db_match.procedure_id))
            );
          return !acceptedKeys.has(buildCorrectionKey(a, db_match.procedure_id));
        });
        if (firstUnresolved) {
          onAcceptCorrection(
            buildCorrectionKey(firstUnresolved, db_match.procedure_id),
            buildAutoCorrection(firstUnresolved, pdf_line, db_match),
          );
        }
      } else if (currentIssue.type === "TooManyMatchIssue") {
        goNext();
      }
    }
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [
    currentIssue,
    isResolved,
    goNext,
    onAcceptCorrection,
    acceptedKeys,
    autoCorrections,
    cardBusy,
  ]);

  if (sortedIssues.length === 0) {
    return (
      <div className="m3-card-elevated flex flex-col items-center justify-center gap-3 py-12 text-center">
        <div className="w-12 h-12 rounded-full bg-m3-success-container flex items-center justify-center">
          <Check size={24} className="text-m3-on-success-container" />
        </div>
        <p className="text-base font-medium text-m3-on-surface">{t("results.all_correct")}</p>
      </div>
    );
  }

  const total = sortedIssues.length;
  const progressPct = total > 0 ? Math.round((resolvedCount / total) * 100) : 0;

  return (
    <div className="space-y-4">
      {/* Progress bar */}
      <div className="space-y-1.5">
        <div className="flex items-center justify-between text-sm">
          <span className="text-m3-on-surface-variant">
            {t("results.progress", { resolved: resolvedCount, total })}
          </span>
          {blockingCount > 0 && (
            <Tag tone="action">{t("modal.blocking.banner", { count: blockingCount })}</Tag>
          )}
        </div>
        <div className="h-2 w-full rounded-full bg-m3-surface-container-highest overflow-hidden">
          <div
            className="h-full rounded-full bg-m3-primary transition-all duration-300"
            style={{ width: `${progressPct}%` }}
          />
        </div>
      </div>

      {/* Step navigator */}
      <div className="flex items-center justify-between gap-3">
        <button
          id="reconciliation-results-previous"
          type="button"
          onClick={goPrev}
          disabled={currentIndex === 0}
          className="m3-icon-button-primary disabled:opacity-30 disabled:cursor-not-allowed"
          aria-label={t("results.prev_aria")}
        >
          <ArrowLeft size={18} />
        </button>

        <div className="flex items-center gap-2 text-sm text-m3-on-surface-variant">
          <span>{t("results.step_nav", { current: currentIndex + 1, total })}</span>
          {currentIssue && isResolved(currentIssue) && (
            <>
              <Check size={14} className="text-m3-success" />
              {/* PDM-062 — un-handle / modify a resolved anomaly (corrections are
                  staged + reversible until explicit Validate). */}
              {/* reviewer-frontend FP: fixed id is unambiguous — the step navigator
                  renders only the current issue, so at most one undo button is in
                  the DOM; an index suffix would be less stable across navigation. */}
              <button
                type="button"
                id="reconciliation-undo-correction"
                onClick={() => onUnacceptCorrection(correctionKeysForMatch(currentIssue))}
                className="inline-flex items-center gap-1 text-xs font-medium text-m3-primary hover:underline"
                aria-label={t("results.action.undo_aria")}
              >
                <Undo2 size={13} />
                {t("results.action.undo")}
              </button>
            </>
          )}
        </div>

        <button
          id="reconciliation-results-next"
          type="button"
          onClick={goNext}
          disabled={currentIndex === total - 1}
          className="m3-icon-button-primary disabled:opacity-30 disabled:cursor-not-allowed"
          aria-label={t("results.next_aria")}
        >
          <ArrowRight size={18} />
        </button>
      </div>

      {/* Current issue card */}
      {currentIssue && (
        <div className="animate-fadeIn">
          {currentIssue.type === "NotFoundIssue" && (
            <NotFoundCard
              key={currentIssue.data.pdf_line.line_index}
              line={currentIssue.data.pdf_line}
              nearbyCandidates={offeredNearbyCandidates(currentIssue.data, autoCorrections)}
              ssnHolder={currentIssue.data.ssn_holder}
              refundSources={offeredRefundSources(currentIssue.data, autoCorrections)}
              acceptedKeys={acceptedKeys}
              autoCorrections={autoCorrections}
              onAcceptCorrection={onAcceptCorrection}
              onBusyChange={setCardBusy}
            />
          )}
          {currentIssue.type === "SingleMatchIssue" && (
            <SingleMatchCard
              pdfLine={currentIssue.data.pdf_line}
              dbMatch={currentIssue.data.db_match}
              acceptedKeys={acceptedKeys}
              autoCorrections={autoCorrections}
              onAcceptCorrection={onAcceptCorrection}
            />
          )}
          {currentIssue.type === "GroupMatchIssue" && (
            <GroupMatchCard
              pdfLine={currentIssue.data.pdf_line}
              dbMatches={currentIssue.data.db_matches}
              acceptedKeys={acceptedKeys}
              autoCorrections={autoCorrections}
              onAcceptCorrection={onAcceptCorrection}
              onStageCorrection={onStageCorrection}
              onUnacceptCorrection={onUnacceptCorrection}
              unreadAmounts={unreadAmounts}
              onAmountUnread={markAmountUnread}
            />
          )}
          {currentIssue.type === "TooManyMatchIssue" && (
            <TooManyCard
              pdfLine={currentIssue.data.pdf_line}
              count={currentIssue.data.candidate_ids.length}
            />
          )}
        </div>
      )}

      {/* Dot navigation */}
      {total > 1 && (
        <div className="flex items-center justify-center gap-1.5 pt-1">
          {sortedIssues.map((issue, i) => {
            const issueKey =
              issue.type === "NotFoundIssue"
                ? `nf-${issue.data.pdf_line.line_index}`
                : issue.type === "SingleMatchIssue"
                  ? `sm-${issue.data.db_match.procedure_id}`
                  : issue.type === "GroupMatchIssue"
                    ? `gm-${issue.data.db_matches.map((m) => m.procedure_id).join("-")}`
                    : `tm-${issue.data.pdf_line.line_index}`;
            return (
              <button
                id={`reconciliation-results-go-to-${issueKey}`}
                key={issueKey}
                type="button"
                onClick={() => goTo(i)}
                className={`rounded-full transition-all ${
                  i === currentIndex
                    ? "w-4 h-2 bg-m3-primary"
                    : isResolved(issue)
                      ? "w-2 h-2 bg-m3-success/60"
                      : "w-2 h-2 bg-m3-outline/30 hover:bg-m3-outline/60"
                }`}
                aria-label={t("results.dot_aria", { index: i + 1 })}
              />
            );
          })}
        </div>
      )}
    </div>
  );
}
