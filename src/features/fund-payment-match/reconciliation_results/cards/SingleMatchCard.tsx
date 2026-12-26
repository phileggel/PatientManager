/**
 * SingleMatchCard - Issue card for a PDF line with one matching procedure but anomalies.
 *
 * Displays a side-by-side comparison table (PDF vs recorded procedure), then the actions of
 * what is left to settle.
 *
 * Sources: acceptedKeys (parent correction state), onAcceptCorrection callback.
 */

import { useTranslation } from "react-i18next";
import type { AutoCorrection, DbMatch, NormalizedPdfLine } from "@/bindings";
import {
  anomalyLabelKey,
  buildCorrectionKey,
  openDifferences,
} from "../../shared/correctionPresenter";
import { IssueChip, PdfSummary, ResolvedBadge } from "./CardParts";
import { DifferenceActions } from "./DifferenceActions";
import { ProcedureComparison } from "./ProcedureComparison";

interface SingleMatchCardProps {
  pdfLine: NormalizedPdfLine;
  dbMatch: DbMatch;
  acceptedKeys: Set<string>;
  onAcceptCorrection: (key: string, correction: AutoCorrection) => void;
}

export function SingleMatchCard({
  pdfLine,
  dbMatch,
  acceptedKeys,
  onAcceptCorrection,
}: SingleMatchCardProps) {
  const { t } = useTranslation("fund-payment-match");
  const isResolved = openDifferences(dbMatch, acceptedKeys).length === 0;
  // A disputed amount still differs: the chip keeps naming it.
  const uncorrected = dbMatch.anomalies.find(
    (a) => !acceptedKeys.has(buildCorrectionKey(a, dbMatch.procedure_id)),
  );

  return (
    <div className="m3-card-elevated space-y-4">
      <div className="flex items-start justify-between gap-3">
        <IssueChip
          label={t(uncorrected ? anomalyLabelKey(uncorrected) : "results.issue_type.single_match")}
        />
        {isResolved && <ResolvedBadge label={t("results.resolved.label")} />}
      </div>

      <PdfSummary line={pdfLine} />
      <ProcedureComparison pdfLine={pdfLine} procedure={dbMatch} acceptedKeys={acceptedKeys} />
      {!isResolved && (
        <DifferenceActions
          pdfLine={pdfLine}
          procedure={dbMatch}
          acceptedKeys={acceptedKeys}
          onAcceptCorrection={onAcceptCorrection}
        />
      )}
    </div>
  );
}
