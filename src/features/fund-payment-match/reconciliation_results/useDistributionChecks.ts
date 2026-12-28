/**
 * useDistributionChecks — asks the backend whether each distribution shown is accepted
 * (FPA-304), at each amount or choice changed (PDM-037). The screen never judges it.
 *
 * Until the answer, and after a check that failed, a distribution is not accepted.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AutoCorrection, DistributionShare, ReconciliationMatch } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import { toDistributionShares } from "../shared/distributionPresenter";
import { presentReconciliationErrorState } from "../shared/errorPresenter";

const TAG = "[useDistributionChecks]";

/** What the backend said of a distribution, as it was when asked. */
interface Answer {
  asked: string;
  isAccepted: boolean;
}

type DistributionState = "waiting" | "accepted" | "notAccepted";

interface Distribution {
  lineAmount: number;
  shares: DistributionShare[];
  /** Its shares as one text, to know a distribution that changed. */
  asked: string;
}

/** The distributions the backend can judge, by line: every amount is read (NUM-014). */
function readDistributions(
  issues: ReconciliationMatch[],
  acceptedKeys: ReadonlySet<string>,
  autoCorrections: ReadonlyMap<string, AutoCorrection>,
  unreadAmounts: ReadonlySet<string>,
): Map<number, Distribution> {
  const read = new Map<number, Distribution>();
  for (const issue of issues) {
    if (issue.type !== "GroupMatchIssue") continue;
    const { pdf_line, db_matches } = issue.data;
    if (db_matches.some((match) => unreadAmounts.has(match.procedure_id))) continue;
    const shares = toDistributionShares(db_matches, acceptedKeys, autoCorrections);
    read.set(pdf_line.line_index, {
      lineAmount: pdf_line.amount,
      shares,
      asked: JSON.stringify(shares),
    });
  }
  return read;
}

export function useDistributionChecks(
  issues: ReconciliationMatch[],
  acceptedKeys: ReadonlySet<string>,
  autoCorrections: ReadonlyMap<string, AutoCorrection>,
  unreadAmounts: ReadonlySet<string>,
): (lineIndex: number) => DistributionState {
  const { t } = useTranslation("fund-payment-match");
  const [answers, setAnswers] = useState<ReadonlyMap<number, Answer>>(new Map());
  // The distribution awaited or answered for each line: an answer to an earlier one is ignored,
  // and every answer once the window is closed. Per line, not a flag of the effect: a change on
  // one line must not drop the answers the others still wait for.
  const askedRef = useRef(new Map<number, string>());
  useEffect(() => {
    const asked = askedRef.current;
    return () => asked.clear();
  }, []);

  const distributions = useMemo(
    () => readDistributions(issues, acceptedKeys, autoCorrections, unreadAmounts),
    [issues, acceptedKeys, autoCorrections, unreadAmounts],
  );

  const check = useCallback(
    async (lineIndex: number, { lineAmount, shares, asked }: Distribution) => {
      const isStale = () => askedRef.current.get(lineIndex) !== asked;
      const answer = (isAccepted: boolean) =>
        setAnswers((prev) => new Map(prev).set(lineIndex, { asked, isAccepted }));
      try {
        const result = await gateway.checkDistribution(lineAmount, shares);
        if (isStale()) return;
        answer(result.success && result.data);
        if (result.success) return;
        const { key, params } = presentReconciliationErrorState({
          kind: "typed",
          error: result.error,
        });
        toastService.showSilently("error", t(key, params));
      } catch (err) {
        logger.error(`${TAG} Distribution check threw`, { err });
        if (isStale()) return;
        answer(false);
        toastService.showSilently("error", t("modal.error.unknown"));
      }
    },
    [t],
  );

  useEffect(() => {
    for (const lineIndex of askedRef.current.keys()) {
      if (!distributions.has(lineIndex)) askedRef.current.delete(lineIndex);
    }
    for (const [lineIndex, distribution] of distributions) {
      if (askedRef.current.get(lineIndex) === distribution.asked) continue;
      askedRef.current.set(lineIndex, distribution.asked);
      // Its last answer goes: it may be for these amounts, on a procedure changed since.
      setAnswers((prev) => new Map([...prev].filter(([line]) => line !== lineIndex)));
      check(lineIndex, distribution);
    }
  }, [distributions, check]);

  return useCallback(
    (lineIndex: number) => {
      const distribution = distributions.get(lineIndex);
      if (!distribution) return "notAccepted";
      const answer = answers.get(lineIndex);
      if (answer?.asked !== distribution.asked) return "waiting";
      return answer.isAccepted ? "accepted" : "notAccepted";
    },
    [distributions, answers],
  );
}
