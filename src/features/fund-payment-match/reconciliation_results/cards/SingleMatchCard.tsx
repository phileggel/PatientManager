/**
 * SingleMatchCard - Issue card for a PDF line with one matching procedure but anomalies.
 *
 * Displays a side-by-side comparison table (PDF vs recorded procedure).
 * One action button per unresolved anomaly (amount, fund, date); the amount dispute only
 * when the fund paid less than billed (FPA-210).
 *
 * Sources: acceptedKeys, autoCorrections (parent correction state), onAcceptCorrection callback.
 */

import { Check } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AutoCorrection, DbMatch, NormalizedPdfLine } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { Button } from "@/ui/components/button";
import { useFormatters } from "@/ui/format/formatters";
import {
  buildAutoCorrection,
  buildCorrectionKey,
  buildDisputeCorrection,
  buildDisputeKey,
} from "../../shared/correctionPresenter";
import { IssueChip, PdfLineDate, PdfSummary, ResolvedBadge } from "./CardParts";

interface SingleMatchCardProps {
  pdfLine: NormalizedPdfLine;
  dbMatch: DbMatch;
  acceptedKeys: Set<string>;
  autoCorrections: Map<string, AutoCorrection>;
  onAcceptCorrection: (key: string, correction: AutoCorrection) => void;
}

function anomalyBadgeLabel(anomaly: string, t: (k: string) => string): string {
  if (anomaly === "AmountMismatch") return t("results.badge.amount_mismatch");
  if (anomaly === "FundMismatch") return t("results.badge.fund_mismatch");
  return t("results.badge.date_mismatch");
}

export function SingleMatchCard({
  pdfLine,
  dbMatch,
  acceptedKeys,
  autoCorrections,
  onAcceptCorrection,
}: SingleMatchCardProps) {
  const { t } = useTranslation("fund-payment-match");
  const { formatCurrency, formatDate } = useFormatters();
  const funds = useCacheStore((s) => s.funds);

  const formatFundLabel = (fundId: string | null): string => {
    if (!fundId) return "—";
    const fund = funds.find((f) => f.id === fundId);
    return fund ? `${fund.fund_identifier} (${fund.name})` : fundId;
  };

  const disputeKey = buildDisputeKey(dbMatch.procedure_id);
  const disputed = acceptedKeys.has(disputeKey);

  const allAnomaliesResolved = dbMatch.anomalies.every((a) => {
    if (a === "AmountMismatch") {
      return acceptedKeys.has(buildCorrectionKey(a, dbMatch.procedure_id)) || disputed;
    }
    return acceptedKeys.has(buildCorrectionKey(a, dbMatch.procedure_id));
  });
  const corrAmount = autoCorrections.get(
    buildCorrectionKey("AmountMismatch", dbMatch.procedure_id),
  );
  const effectiveAmount =
    corrAmount && "AmountMismatch" in corrAmount
      ? corrAmount.AmountMismatch.pdf_amount
      : dbMatch.amount || 0;
  const amountOk = disputed || pdfLine.amount === effectiveAmount;
  // FPA-210: a dispute records that the fund paid less than billed.
  const disputable = pdfLine.amount < (dbMatch.amount || 0);
  const isResolved = allAnomaliesResolved && amountOk;

  const unresolvedAnomaly = dbMatch.anomalies.find(
    (a) => !acceptedKeys.has(buildCorrectionKey(a, dbMatch.procedure_id)),
  );
  const chipLabel = unresolvedAnomaly
    ? anomalyBadgeLabel(unresolvedAnomaly, t)
    : t("results.issue_type.single_match");

  return (
    <div className="m3-card-elevated space-y-4">
      <div className="flex items-start justify-between gap-3">
        <IssueChip label={chipLabel} />
        {isResolved && <ResolvedBadge label={t("results.resolved.label")} />}
      </div>

      <PdfSummary line={pdfLine} />

      {/* Comparison table */}
      <div className="rounded-lg border border-m3-outline/20 overflow-hidden">
        <div className="grid grid-cols-3 bg-m3-surface-container px-4 py-2 text-[11px] font-semibold text-m3-on-surface-variant uppercase tracking-wide">
          <span />
          <span className="text-center text-m3-primary">{t("results.pdf.label")}</span>
          <span className="text-center">{t("results.db.label")}</span>
        </div>

        {dbMatch.anomalies.map((anomaly) => {
          const key = buildCorrectionKey(anomaly, dbMatch.procedure_id);
          const accepted = acceptedKeys.has(key);
          const pdfValue =
            anomaly === "AmountMismatch" ? (
              formatCurrency(pdfLine.amount)
            ) : anomaly === "FundMismatch" ? (
              pdfLine.fund_name
            ) : (
              <PdfLineDate line={pdfLine} />
            );
          const dbValue =
            anomaly === "AmountMismatch"
              ? formatCurrency(dbMatch.amount || 0)
              : anomaly === "FundMismatch"
                ? formatFundLabel(dbMatch.fund_id)
                : formatDate(dbMatch.procedure_date);

          return (
            <div
              key={anomaly}
              className="grid grid-cols-3 items-center px-4 py-3 border-t border-m3-outline/10 gap-2"
            >
              <span className="text-xs font-medium text-m3-on-surface-variant">
                {anomalyBadgeLabel(anomaly, t)}
              </span>
              <span className="text-center text-sm font-semibold text-m3-primary">{pdfValue}</span>
              <div className="flex items-center justify-center gap-2">
                <span
                  className={`text-sm ${accepted ? "line-through text-m3-on-surface-variant/50" : "text-m3-on-surface"}`}
                >
                  {dbValue}
                </span>
                {accepted && <Check size={14} className="text-m3-success shrink-0" />}
              </div>
            </div>
          );
        })}
      </div>

      {/* Action buttons */}
      {!isResolved && (
        <div className="space-y-2">
          {dbMatch.anomalies
            .filter((a) => {
              if (a === "AmountMismatch")
                return !disputed && !acceptedKeys.has(buildCorrectionKey(a, dbMatch.procedure_id));
              return !acceptedKeys.has(buildCorrectionKey(a, dbMatch.procedure_id));
            })
            .map((anomaly) => {
              if (anomaly === "AmountMismatch") {
                const key = buildCorrectionKey(anomaly, dbMatch.procedure_id);
                return (
                  <div key={anomaly} className="flex gap-2">
                    <Button
                      id={`fund-payment-match-single-correct-amount-${dbMatch.procedure_id}`}
                      variant="primary"
                      fullWidth
                      onClick={() =>
                        onAcceptCorrection(key, buildAutoCorrection(anomaly, pdfLine, dbMatch))
                      }
                    >
                      {t("results.action.correct_amount", {
                        amount: formatCurrency(pdfLine.amount),
                      })}
                    </Button>
                    {disputable && (
                      <Button
                        id={`fund-payment-match-single-dispute-${dbMatch.procedure_id}`}
                        variant="secondary"
                        onClick={() =>
                          onAcceptCorrection(
                            disputeKey,
                            buildDisputeCorrection(dbMatch.procedure_id, pdfLine.amount),
                          )
                        }
                      >
                        {t("results.action.dispute_amount", {
                          amount: formatCurrency(pdfLine.amount),
                        })}
                      </Button>
                    )}
                  </div>
                );
              }
              const key = buildCorrectionKey(anomaly, dbMatch.procedure_id);
              const label =
                anomaly === "FundMismatch"
                  ? t("results.action.correct_fund")
                  : t("results.action.correct_date");
              return (
                <Button
                  id={`fund-payment-match-single-correct-${anomaly === "FundMismatch" ? "fund" : "date"}-${dbMatch.procedure_id}`}
                  key={anomaly}
                  variant="primary"
                  fullWidth
                  onClick={() =>
                    onAcceptCorrection(key, buildAutoCorrection(anomaly, pdfLine, dbMatch))
                  }
                >
                  {label}
                </Button>
              );
            })}
        </div>
      )}
    </div>
  );
}
