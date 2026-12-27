/**
 * Hook for ReconciliationResults.
 * Computes resolved issue count, navigation state (step-by-step), and sorted issue list.
 * Reports resolved count upward via onReportResolvedCount.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { AutoCorrection, ReconciliationMatch, ReconciliationResult } from "@/bindings";
import {
  buildNotFoundKey,
  buildRefundLinkKey,
  comparedProcedure,
  correctionKeysForMatch,
  isLinkBeingSettled,
  openDifferences,
} from "../shared/correctionPresenter";
import { isDistributionResolved } from "../shared/distributionPresenter";
import { sortIssuesByPriority } from "../shared/issuePresenter";
import { useDistributionChecks } from "./useDistributionChecks";

export function useReconciliationResults(
  result: ReconciliationResult,
  acceptedKeys: Set<string>,
  autoCorrections: Map<string, AutoCorrection>,
  onReportResolvedCount?: (count: number) => void,
  onReportUnresolvedGroupCount?: (count: number) => void,
  onUnacceptCorrection?: (keys: string[]) => void,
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

  const distributionState = useDistributionChecks(
    sortedIssues,
    acceptedKeys,
    autoCorrections,
    unreadAmounts,
  );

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
      // One procedure, found or linked by hand (PDM-022): nothing left to settle.
      const compared = comparedProcedure(match, acceptedKeys);
      if (compared) return openDifferences(compared, acceptedKeys).length === 0;

      if (match.type === "NotFoundIssue") {
        return (
          acceptedKeys.has(buildNotFoundKey(match.data.pdf_line)) ||
          acceptedKeys.has(buildRefundLinkKey(match.data.pdf_line))
        );
      }

      if (match.type === "GroupMatchIssue") {
        return isDistributionResolved(
          distributionState(match.data.pdf_line.line_index) === "accepted",
          match.data.db_matches,
          acceptedKeys,
        );
      }

      return false; // TooManyMatchIssue: cannot be resolved
    },
    [acceptedKeys, distributionState],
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
  const isCurrentWaiting =
    currentIssue?.type === "GroupMatchIssue" &&
    distributionState(currentIssue.data.pdf_line.line_index) === "waiting";

  // PDM-023 — a link left unsettled on a card no longer shown is dropped with its choices.
  useEffect(() => {
    const dropped = sortedIssues.filter(
      (issue, index) => index !== currentIndex && isLinkBeingSettled(issue, acceptedKeys),
    );
    if (dropped.length === 0) return;
    onUnacceptCorrection?.(dropped.flatMap((issue) => correctionKeysForMatch(issue, acceptedKeys)));
  }, [sortedIssues, currentIndex, acceptedKeys, onUnacceptCorrection]);

  // The card that became resolved while shown, waiting to give way; one already resolved
  // when the user goes to it is none.
  const lastSeenRef = useRef<{ index: number; resolved: boolean } | null>(null);
  const leavingRef = useRef<number | null>(null);

  // PDM-010: half a second after the last change, so that an amount still being typed is
  // not cut short.
  useEffect(() => {
    // Whether the card is resolved is not known until the backend answers (PDM-037).
    if (isCurrentWaiting) return;
    const isCurrentResolved = !!(currentIssue && isResolved(currentIssue));
    const lastSeen = lastSeenRef.current;
    if (!isCurrentResolved || lastSeen?.index !== currentIndex) leavingRef.current = null;
    else if (!lastSeen.resolved) leavingRef.current = currentIndex;
    lastSeenRef.current = { index: currentIndex, resolved: isCurrentResolved };

    if (leavingRef.current === null) return;
    const nextUnresolved = sortedIssues.findIndex(
      (issue, i) => i > currentIndex && !isResolved(issue),
    );
    if (nextUnresolved === -1) return;
    const timer = setTimeout(() => setCurrentIndex(nextUnresolved), 500);
    return () => clearTimeout(timer);
  }, [currentIssue, currentIndex, isCurrentWaiting, isResolved, sortedIssues]);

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
    distributionState,
  };
}
