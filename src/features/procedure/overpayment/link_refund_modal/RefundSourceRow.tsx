import { Link } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { RefundSourceCandidate } from "@/bindings";
import { Button } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { gapText, statusNameKey } from "../shared/presenter";

interface RefundSourceRowProps {
  source: RefundSourceCandidate;
  /** An exact source is the one to expect; a nearby one is checked first. */
  isExact: boolean;
  loading: boolean;
  disabled: boolean;
  onLink: (procedureId: string) => void;
}

/** A procedure a negative line may take back, with its gap when the amounts differ (REF-252). */
export function RefundSourceRow({
  source,
  isExact,
  loading,
  disabled,
  onLink,
}: RefundSourceRowProps) {
  const { t } = useTranslation("overpayment");
  const { formatCurrency, formatDate } = useFormatters();
  const gap = gapText(source.gap);

  return (
    <li className="flex items-center justify-between gap-3 bg-m3-surface-container-low rounded-lg px-3 py-2.5">
      <div className="text-sm min-w-0">
        <span className="font-medium text-m3-on-surface">{source.patient_name ?? "—"}</span>
        {source.ssn && (
          <span className="text-m3-on-surface-variant ml-1 text-xs">· {source.ssn}</span>
        )}
        <div className="text-xs text-m3-on-surface-variant mt-0.5">
          {t("link.received", {
            date: formatDate(source.procedure_date),
            amount: formatCurrency(source.received_amount),
            status: t(statusNameKey(source.payment_status)),
          })}
          {gap && (
            <span className="text-m3-error font-medium">
              {" · "}
              {t(gap.key, { amount: formatCurrency(gap.amount) })}
            </span>
          )}
        </div>
      </div>
      <Button
        id={`link-refund-modal-link-${source.procedure_id}`}
        type="button"
        variant={isExact ? "primary" : "outline"}
        size="sm"
        icon={<Link size={13} />}
        loading={loading}
        disabled={disabled}
        onClick={() => onLink(source.procedure_id)}
      >
        {t("action.link_this")}
      </Button>
    </li>
  );
}
