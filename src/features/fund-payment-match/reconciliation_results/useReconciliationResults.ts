/**
 * Hook for ReconciliationResults.
 * Computes resolved issue count, navigation state (step-by-step), and sorted issue list.
 * Reports resolved count upward via onReportResolvedCount.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { AutoCorrection, ReconciliationMatch, ReconciliationResult } from "@/bindings";
import {
  buildCorrectionKey,
  buildDisputeKey,
  buildLinkProcedureKey,
  buildNotFoundKey,
  buildRefundLinkKey,
} from "../shared/correctionPresenter";
import { sortIssuesByPriority } from "../shared/issuePresenter";

export function useReconciliationResults(
  result: ReconciliationResult,
  acceptedKeys: Set<string>,
  autoCorrections: Map<string, AutoCorrection>,
  onReportResolvedCount?: (count: number) => void,
  onReportUnresolvedGroupCount?: (count: number) => void,
) {
  // Sorted list of actionable issues (perfect matches excluded)
  const sortedIssues = useMemo(() => sortIssuesByPriority(result.matches), [result.matches]);

  const [currentIndex, setCurrentIndex] = useState(0);

  // The procedures whose amount in a distribution is empty or cannot be read (NUM-014).
  const [unreadAmounts, setUnreadAmounts] = useState<Set<string>>(new Set());
  const markAmountUnread = useCallback((procedureId: string, unread: boolean) => {
    setUnreadAmounts((prev) => {
      if (prev.has(procedureId) === unread) return prev;
      const next = new Set(prev);
      if (unread) next.add(procedureId);
      else next.delete(procedureId);
      return next;
    });
  }, []);

  // Keep index in bounds when issues list changes
  useEffect(() => {
    if (currentIndex >= sortedIssues.length && sortedIssues.length > 0) {
      setCurrentIndex(sortedIssues.length - 1);
    }
  }, [sortedIssues.length, currentIndex]);

  const goNext = useCallback(() => {
    setCurrentIndex((i) => Math.min(i + 1, sortedIssues.length - 1));
  }, [sortedIssues.length]);

  const goPrev = useCallback(() => {
    setCurrentIndex((i) => Math.max(i - 1, 0));
  }, []);

  const goTo = useCallback(
    (index: number) => {
      setCurrentIndex(Math.max(0, Math.min(index, sortedIssues.length - 1)));
    },
    [sortedIssues.length],
  );

  const isResolved = useCallback(
    (match: ReconciliationMatch): boolean => {
      if (match.type === "NotFoundIssue") {
        return (
          acceptedKeys.has(buildNotFoundKey(match.data.pdf_line)) ||
          acceptedKeys.has(buildRefundLinkKey(match.data.pdf_line)) ||
          match.data.nearby_candidates.some((c) =>
            acceptedKeys.has(buildLinkProcedureKey(match.data.pdf_line.line_index, c.procedure_id)),
          )
        );
      }

      if (match.type === "SingleMatchIssue") {
        const { pdf_line, db_match } = match.data;
        const disputed = acceptedKeys.has(buildDisputeKey(db_match.procedure_id));
        const allAnomaliesResolved = db_match.anomalies.every((a) => {
          if (a === "AmountMismatch")
            return acceptedKeys.has(buildCorrectionKey(a, db_match.procedure_id)) || disputed;
          return acceptedKeys.has(buildCorrectionKey(a, db_match.procedure_id));
        });
        const corr = autoCorrections.get(
          buildCorrectionKey("AmountMismatch", db_match.procedure_id),
        );
        const amount = corr?.AmountMismatch ? corr.AmountMismatch.pdf_amount : db_match.amount || 0;
        const amountOk = disputed || pdf_line.amount === amount;
        return allAnomaliesResolved && amountOk;
      }

      if (match.type === "GroupMatchIssue") {
        const { pdf_line, db_matches } = match.data;
        if (db_matches.some((m) => unreadAmounts.has(m.procedure_id))) return false;
        const allAnomaliesAccepted = db_matches.every((m) =>
          m.anomalies.every((a) => {
            if (a === "AmountMismatch")
              return (
                acceptedKeys.has(buildCorrectionKey(a, m.procedure_id)) ||
                acceptedKeys.has(buildDisputeKey(m.procedure_id))
              );
            return acceptedKeys.has(buildCorrectionKey(a, m.procedure_id));
          }),
        );
        // FPA-141D: a disputed procedure counts with its paid amount.
        const currentTotal = db_matches.reduce((sum, m) => {
          const dispute = autoCorrections.get(buildDisputeKey(m.procedure_id));
          if (dispute?.DisputeAmount) return sum + dispute.DisputeAmount.paid_amount;
          const corr = autoCorrections.get(buildCorrectionKey("AmountMismatch", m.procedure_id));
          return sum + (corr?.AmountMismatch ? corr.AmountMismatch.pdf_amount : m.amount || 0);
        }, 0);
        const amountOk = pdf_line.amount === currentTotal;
        return allAnomaliesAccepted && amountOk;
      }

      return false; // TooManyMatchIssue: cannot be resolved
    },
    [acceptedKeys, autoCorrections, unreadAmounts],
  );

  const resolvedCount = useMemo(
    () => sortedIssues.filter(isResolved).length,
    [sortedIssues, isResolved],
  );

  const blockingCount = useMemo(
    () => sortedIssues.filter((m) => m.type === "TooManyMatchIssue").length,
    [sortedIssues],
  );

  const unresolvedGroupCount = useMemo(
    () => sortedIssues.filter((m) => m.type === "GroupMatchIssue" && !isResolved(m)).length,
    [sortedIssues, isResolved],
  );

  useEffect(() => {
    onReportResolvedCount?.(resolvedCount);
  }, [resolvedCount, onReportResolvedCount]);

  useEffect(() => {
    onReportUnresolvedGroupCount?.(unresolvedGroupCount);
  }, [unresolvedGroupCount, onReportUnresolvedGroupCount]);

  const currentIssue = sortedIssues[currentIndex] ?? null;

  // Tracks the last observed { index, resolved } pair to detect when a card BECOMES resolved
  // vs when the user navigates to a card that was already resolved.
  const lastSeenRef = useRef<{ index: number; resolved: boolean } | null>(null);

  // Auto-advance to next unresolved issue only when the current card BECOMES resolved.
  // Navigation to an already-resolved card (goPrev / goTo) does not trigger auto-advance
  // because the index changes between the two renders, breaking the "same card" condition.
  useEffect(() => {
    const isCurrentResolved = !!(currentIssue && isResolved(currentIssue));
    const becameResolved =
      isCurrentResolved &&
      lastSeenRef.current !== null &&
      lastSeenRef.current.index === currentIndex &&
      !lastSeenRef.current.resolved;

    lastSeenRef.current = { index: currentIndex, resolved: isCurrentResolved };

    if (!becameResolved) return;
    const nextUnresolved = sortedIssues.findIndex(
      (issue, i) => i > currentIndex && !isResolved(issue),
    );
    if (nextUnresolved === -1) return;
    const timer = setTimeout(() => setCurrentIndex(nextUnresolved), 500);
    return () => clearTimeout(timer);
  }, [currentIssue, currentIndex, isResolved, sortedIssues]);

  return {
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
  };
}
