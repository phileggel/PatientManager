/**
 * When the distribution of a line over several procedures adds up, can be validated and is
 * resolved (PDM-034 to PDM-038): one answer for the card and for the window's count.
 */

import type { AutoCorrection, DbMatch, NormalizedPdfLine } from "@/bindings";
import { buildCorrectionKey, buildDisputeKey } from "./correctionPresenter";

interface Distribution {
  pdfLine: NormalizedPdfLine;
  dbMatches: DbMatch[];
  acceptedKeys: ReadonlySet<string>;
  autoCorrections: ReadonlyMap<string, AutoCorrection>;
  /** The procedures whose amount is empty or cannot be read (NUM-014). */
  unreadAmounts: ReadonlySet<string>;
}

/** The last amount read for a procedure: the paid one when it is disputed (PDM-036). */
export function lastReadAmount(
  match: DbMatch,
  autoCorrections: ReadonlyMap<string, AutoCorrection>,
): number {
  const dispute = autoCorrections.get(buildDisputeKey(match.procedure_id));
  if (dispute?.DisputeAmount) return dispute.DisputeAmount.paid_amount;
  const correction = autoCorrections.get(buildCorrectionKey("AmountMismatch", match.procedure_id));
  return correction?.AmountMismatch?.pdf_amount ?? match.amount ?? 0;
}

const isAmountSettled = (match: DbMatch, acceptedKeys: ReadonlySet<string>) =>
  acceptedKeys.has(buildCorrectionKey("AmountMismatch", match.procedure_id)) ||
  acceptedKeys.has(buildDisputeKey(match.procedure_id));

/** PDM-037 — every amount is read, they add up, and every procedure paid less has its choice. */
export function canValidateDistribution(distribution: Distribution): boolean {
  const { pdfLine, dbMatches, acceptedKeys, autoCorrections, unreadAmounts } = distribution;
  if (dbMatches.some((match) => unreadAmounts.has(match.procedure_id))) return false;
  const amounts = dbMatches.map((match) => lastReadAmount(match, autoCorrections));
  return (
    amounts.reduce((sum, amount) => sum + amount, 0) === pdfLine.amount &&
    dbMatches.every(
      (match, index) =>
        (amounts[index] ?? 0) >= (match.amount ?? 0) || isAmountSettled(match, acceptedKeys),
    )
  );
}

/** PDM-038 — it can be validated, and every difference is corrected or, an amount, disputed. */
export function isDistributionResolved(distribution: Distribution): boolean {
  const { dbMatches, acceptedKeys } = distribution;
  return (
    canValidateDistribution(distribution) &&
    dbMatches.every((match) =>
      match.anomalies.every((anomaly) =>
        anomaly === "AmountMismatch"
          ? isAmountSettled(match, acceptedKeys)
          : acceptedKeys.has(buildCorrectionKey(anomaly, match.procedure_id)),
      ),
    )
  );
}
