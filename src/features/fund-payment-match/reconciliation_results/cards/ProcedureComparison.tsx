/**
 * ProcedureComparison - What differs between a line and the one procedure it takes, found
 * (SingleMatchCard) or linked by hand (NotFoundCard).
 */

import { Check } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AnomalyType, DbMatch, NormalizedPdfLine } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { useFormatters } from "@/ui/format/formatters";
import {
  anomalyLabelKey,
  buildCorrectionKey,
  buildDisputeKey,
} from "../../shared/correctionPresenter";
import { PdfLineDate } from "./CardParts";

interface ProcedureComparisonProps {
  pdfLine: NormalizedPdfLine;
  procedure: DbMatch;
  acceptedKeys: Set<string>;
  /** The patient of a procedure linked by hand, named above what differs. */
  linkedPatient?: string;
}

export function ProcedureComparison({
  pdfLine,
  procedure,
  acceptedKeys,
  linkedPatient,
}: ProcedureComparisonProps) {
  const { t } = useTranslation("fund-payment-match");
  const { formatCurrency, formatDate } = useFormatters();
  const funds = useCacheStore((s) => s.funds);

  const formatFundLabel = (fundId: string | null): string => {
    if (!fundId) return "—";
    const fund = funds.find((f) => f.id === fundId);
    return fund ? `${fund.fund_identifier} (${fund.name})` : fundId;
  };
  const isLinked = linkedPatient !== undefined;
  const isDisputed = acceptedKeys.has(buildDisputeKey(procedure.procedure_id));

  const pdfValue = (anomaly: AnomalyType) => {
    if (anomaly === "AmountMismatch") return formatCurrency(pdfLine.amount);
    if (anomaly === "FundMismatch") return pdfLine.fund_name;
    return <PdfLineDate line={pdfLine} />;
  };
  const dbValue = (anomaly: AnomalyType) => {
    if (anomaly === "FundMismatch") return formatFundLabel(procedure.fund_id);
    if (anomaly === "DateMismatch") return formatDate(procedure.procedure_date);
    const amount = formatCurrency(procedure.amount || 0);
    return isLinked && isDisputed ? `${amount} · ${t("results.action.disputed")}` : amount;
  };

  return (
    <div className="rounded-lg border border-m3-outline/20 overflow-hidden">
      {isLinked && (
        <p className="px-4 py-2 text-sm">
          <span className="font-medium text-m3-on-surface">{linkedPatient}</span>
          <span className="text-xs text-m3-on-surface-variant">
            {" "}
            · {formatDate(procedure.procedure_date)}
          </span>
        </p>
      )}
      <div className="grid grid-cols-3 bg-m3-surface-container px-4 py-2 text-[11px] font-semibold text-m3-on-surface-variant uppercase tracking-wide">
        <span />
        <span className="text-center text-m3-primary">{t("results.pdf.label")}</span>
        <span className="text-center">{t("results.db.label")}</span>
      </div>

      {procedure.anomalies.map((anomaly) => {
        const accepted = acceptedKeys.has(buildCorrectionKey(anomaly, procedure.procedure_id));
        return (
          <div
            key={anomaly}
            className="grid grid-cols-3 items-center px-4 py-3 border-t border-m3-outline/10 gap-2"
          >
            <span className="text-xs font-medium text-m3-on-surface-variant">
              {t(anomalyLabelKey(anomaly))}
            </span>
            <span className="text-center text-sm font-semibold text-m3-primary">
              {pdfValue(anomaly)}
            </span>
            <div className="flex items-center justify-center gap-2">
              <span
                className={`text-sm ${accepted ? "line-through text-m3-on-surface-variant/50" : "text-m3-on-surface"}`}
              >
                {dbValue(anomaly)}
              </span>
              {accepted && <Check size={14} className="text-m3-success shrink-0" />}
            </div>
          </div>
        );
      })}
    </div>
  );
}
