/**
 * DifferenceActions - One button per difference left between a line and the one procedure it
 * takes; an amount can also be disputed when the fund paid less than billed (PDM-021).
 */

import { useTranslation } from "react-i18next";
import type { AutoCorrection, DbMatch, NormalizedPdfLine } from "@/bindings";
import { Button } from "@/ui/components/button";
import { useFormatters } from "@/ui/format/formatters";
import {
  buildAutoCorrection,
  buildCorrectionKey,
  buildDisputeCorrection,
  buildDisputeKey,
  openDifferences,
} from "../../shared/correctionPresenter";

interface DifferenceActionsProps {
  pdfLine: NormalizedPdfLine;
  procedure: DbMatch;
  acceptedKeys: Set<string>;
  onAcceptCorrection: (key: string, correction: AutoCorrection) => void;
}

export function DifferenceActions({
  pdfLine,
  procedure,
  acceptedKeys,
  onAcceptCorrection,
}: DifferenceActionsProps) {
  const { t } = useTranslation("fund-payment-match");
  const { formatCurrency } = useFormatters();
  const { procedure_id } = procedure;
  const disputable = pdfLine.amount < (procedure.amount || 0);
  const amount = formatCurrency(pdfLine.amount);

  return (
    <div className="space-y-2">
      {openDifferences(procedure, acceptedKeys).map((anomaly) => {
        const correct = () =>
          onAcceptCorrection(
            buildCorrectionKey(anomaly, procedure_id),
            buildAutoCorrection(anomaly, pdfLine, procedure),
          );
        if (anomaly === "AmountMismatch") {
          return (
            <div key={anomaly} className="flex gap-2">
              <Button
                id={`fund-payment-match-single-correct-amount-${procedure_id}`}
                variant="primary"
                fullWidth
                onClick={correct}
              >
                {t("results.action.correct_amount", { amount })}
              </Button>
              {disputable && (
                <Button
                  id={`fund-payment-match-single-dispute-${procedure_id}`}
                  variant="secondary"
                  onClick={() =>
                    onAcceptCorrection(
                      buildDisputeKey(procedure_id),
                      buildDisputeCorrection(procedure_id, pdfLine.amount),
                    )
                  }
                >
                  {t("results.action.dispute_amount", { amount })}
                </Button>
              )}
            </div>
          );
        }
        const field = anomaly === "FundMismatch" ? "fund" : "date";
        return (
          <Button
            id={`fund-payment-match-single-correct-${field}-${procedure_id}`}
            key={anomaly}
            variant="primary"
            fullWidth
            onClick={correct}
          >
            {t(field === "fund" ? "results.action.correct_fund" : "results.action.correct_date")}
          </Button>
        );
      })}
    </div>
  );
}
