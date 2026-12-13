/**
 * RefundSourceChoices - The procedures a negative line may take back (FPA-241),
 * offered on its card: the exact ones first, then the nearby ones to check.
 */

import { Link } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { LineRefundSource, LineRefundSources } from "@/bindings";
import { Button } from "@/ui/components/button";
import { useFormatters } from "@/ui/format/formatters";
import { sourceGapText, sourceStatusKey } from "../../shared/refundSourcePresenter";
import { CardDivider } from "./CardParts";

interface RefundSourceChoicesProps {
  lineIndex: number;
  sources: LineRefundSources;
  onLink: (source: LineRefundSource) => void;
}

export function RefundSourceChoices({ lineIndex, sources, onLink }: RefundSourceChoicesProps) {
  const { t } = useTranslation("fund-payment-match");

  if (sources.exact.length + sources.nearby.length === 0) {
    return (
      <p
        id={`fund-payment-match-refund-sources-${lineIndex}-empty`}
        className="text-sm text-m3-on-surface-variant"
      >
        {t("results.taken_back.none")}
      </p>
    );
  }

  const renderSources = (title: string, list: LineRefundSource[], isExact: boolean) =>
    list.length > 0 && (
      <div className="space-y-2">
        <CardDivider>{title}</CardDivider>
        <ul className="space-y-2" aria-label={title}>
          {list.map((source) => (
            <RefundSourceChoice
              key={source.procedure_id}
              id={`fund-payment-match-refund-source-${lineIndex}-link-${source.procedure_id}`}
              source={source}
              isExact={isExact}
              onLink={onLink}
            />
          ))}
        </ul>
      </div>
    );

  return (
    <>
      {renderSources(t("overpayment:link.exact"), sources.exact, true)}
      {renderSources(t("overpayment:link.nearby"), sources.nearby, false)}
    </>
  );
}

interface RefundSourceChoiceProps {
  id: string;
  source: LineRefundSource;
  /** An exact source is the one to expect; a nearby one is checked first. */
  isExact: boolean;
  onLink: (source: LineRefundSource) => void;
}

function RefundSourceChoice({ id, source, isExact, onLink }: RefundSourceChoiceProps) {
  const { t } = useTranslation("fund-payment-match");
  const { formatCurrency, formatDate } = useFormatters();
  const gap = sourceGapText(source.gap);

  return (
    <li className="flex items-center justify-between gap-3 bg-m3-surface-container-low rounded-lg px-3 py-2.5">
      <div className="text-sm min-w-0">
        <span className="font-medium text-m3-on-surface">{source.patient_name ?? "—"}</span>
        {source.ssn && (
          <span className="text-m3-on-surface-variant ml-1 text-xs">· {source.ssn}</span>
        )}
        <div className="text-xs text-m3-on-surface-variant mt-0.5">
          {t("overpayment:link.received", {
            date: formatDate(source.procedure_date),
            amount: formatCurrency(source.received_amount),
            status: t(sourceStatusKey(source.payment_status)),
          })}
          {gap && (
            <span className="text-m3-error font-medium">
              {" · "}
              {t(gap.key, { amount: formatCurrency(gap.amount) })}
            </span>
          )}
        </div>
        {source.has_other_ssn && (
          <p className="text-xs text-m3-error font-medium mt-0.5">
            {t("results.taken_back.other_ssn")}
          </p>
        )}
      </div>
      <Button
        id={id}
        variant={isExact ? "primary" : "outline"}
        size="sm"
        icon={<Link size={13} />}
        onClick={() => onLink(source)}
      >
        {t("results.action.link")}
      </Button>
    </li>
  );
}
