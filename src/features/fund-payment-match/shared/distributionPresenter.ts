/**
 * The distribution of a line over several procedures (PDM-034 to PDM-038): what is asked of
 * the backend, which judges it (FPA-304), and when the card is resolved.
 */

import type { AutoCorrection, DbMatch, DistributionShare } from "@/bindings";
import { buildCorrectionKey, buildDisputeKey } from "./correctionPresenter";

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

function choiceOf(
  { procedure_id }: DbMatch,
  acceptedKeys: ReadonlySet<string>,
): DistributionShare["choice"] {
  if (acceptedKeys.has(buildDisputeKey(procedure_id))) return "Disputed";
  return acceptedKeys.has(buildCorrectionKey("AmountMismatch", procedure_id)) ? "Corrected" : null;
}

/** The distribution as the card shows it: each procedure's amount, and the user's choice. */
export function toDistributionShares(
  dbMatches: DbMatch[],
  acceptedKeys: ReadonlySet<string>,
  autoCorrections: ReadonlyMap<string, AutoCorrection>,
): DistributionShare[] {
  return dbMatches.map((match) => ({
    procedure_id: match.procedure_id,
    amount: lastReadAmount(match, autoCorrections),
    choice: choiceOf(match, acceptedKeys),
  }));
}

/** PDM-038 — the backend accepts it, and every difference is corrected or, an amount, disputed. */
export function isDistributionResolved(
  isAccepted: boolean,
  dbMatches: DbMatch[],
  acceptedKeys: ReadonlySet<string>,
): boolean {
  return (
    isAccepted &&
    dbMatches.every((match) =>
      match.anomalies.every((anomaly) =>
        anomaly === "AmountMismatch"
          ? choiceOf(match, acceptedKeys) !== null
          : acceptedKeys.has(buildCorrectionKey(anomaly, match.procedure_id)),
      ),
    )
  );
}
