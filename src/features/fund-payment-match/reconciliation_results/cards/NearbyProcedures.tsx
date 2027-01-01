/**
 * NearbyProcedures - The procedures a line not found can be linked to (FPA-161), each with
 * its fund, the payment expected when it is not the fund's, and what differs from the line.
 */

import { Link } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { NotFoundCandidate } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { Button } from "@/ui/components/button";
import { useFormatters } from "@/ui/format/formatters";
import { anomalyLabelKey } from "../../shared/correctionPresenter";
import { EXPECTED_PAYMENT_KEYS } from "../../shared/nearbyCandidatePresenter";
import { sourceGapText } from "../../shared/refundSourcePresenter";
import { CardDivider } from "./CardParts";

interface NearbyProceduresProps {
  lineIndex: number;
  candidates: NotFoundCandidate[];
  onLink: (candidate: NotFoundCandidate) => void;
}

export function NearbyProcedures({ lineIndex, candidates, onLink }: NearbyProceduresProps) {
  const { t } = useTranslation("fund-payment-match");
  const { formatCurrency, formatDate } = useFormatters();
  const funds = useCacheStore((s) => s.funds);

  const fundName = (fundId: string | null) =>
    fundId ? (funds.find((f) => f.id === fundId)?.name ?? fundId) : t("results.nearby.no_fund");
  const expectedOf = ({ expected_payment_method }: NotFoundCandidate) => {
    const key = EXPECTED_PAYMENT_KEYS[expected_payment_method];
    return key && t(key);
  };
  const differencesOf = ({ gap, differences }: NotFoundCandidate) =>
    differences.map((difference) => {
      const text = difference === "AmountMismatch" ? sourceGapText(gap) : null;
      return text
        ? t(text.key, { amount: formatCurrency(text.amount) })
        : t(anomalyLabelKey(difference));
    });

  return (
    <div className="space-y-2">
      <CardDivider>{t("results.nearby.title")}</CardDivider>
      {candidates.map((candidate) => (
        <div
          key={candidate.procedure_id}
          className="flex items-center justify-between gap-3 bg-m3-surface-container-low rounded-lg px-3 py-2.5"
        >
          <div className="text-sm min-w-0">
            <span className="font-medium text-m3-on-surface">{candidate.patient_name}</span>
            <span className="text-m3-on-surface-variant ml-1 text-xs">· {candidate.ssn}</span>
            <div className="text-xs text-m3-on-surface-variant mt-0.5">
              {formatDate(candidate.procedure_date)} · {formatCurrency(candidate.amount)} ·{" "}
              {fundName(candidate.fund_id)}
              {expectedOf(candidate) && (
                <>
                  {" · "}
                  <span className="font-medium text-m3-on-surface">{expectedOf(candidate)}</span>
                </>
              )}
              {candidate.differences.length > 0 && (
                <>
                  {" · "}
                  <span className="text-m3-error">{differencesOf(candidate).join(" · ")}</span>
                </>
              )}
            </div>
          </div>
          <Button
            id={`fund-payment-match-not-found-${lineIndex}-link-${candidate.procedure_id}`}
            variant="outline"
            size="sm"
            icon={<Link size={13} />}
            onClick={() => onLink(candidate)}
          >
            {t("results.action.link")}
          </Button>
        </div>
      ))}
    </div>
  );
}
