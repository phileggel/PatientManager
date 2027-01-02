import { Check } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { StatementRecap } from "@/bindings";
import { useFormatters } from "@/ui/format/formatters";

interface AllCorrectCardProps {
  recap: StatementRecap;
}

/** A statement with no issue: what its validation will record. */
export function AllCorrectCard({ recap }: AllCorrectCardProps) {
  const { t } = useTranslation("fund-payment-match");
  const { formatCurrency, formatDate } = useFormatters();
  const procedures = (count: number) => t("results.recap.procedures", { count });

  return (
    <div className="m3-card-elevated flex flex-col items-center justify-center gap-3 py-12 text-center">
      <div className="w-12 h-12 rounded-full bg-m3-success-container flex items-center justify-center">
        <Check size={24} className="text-m3-on-success-container" />
      </div>
      <p className="text-base font-medium text-m3-on-surface">{t("results.all_correct")}</p>
      <p id="reconciliation-results-recap" className="text-sm text-m3-on-surface">
        {procedures(recap.procedure_count)} · {formatCurrency(recap.total_amount)}
      </p>
      <ul
        id="reconciliation-results-recap-payments"
        className="flex flex-col gap-1 text-sm text-m3-on-surface-variant"
      >
        {recap.payments.map((payment, index) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: two payments may be alike, and the list never changes
          <li key={index}>
            {payment.fund_label} · {formatDate(payment.payment_date)} ·{" "}
            {procedures(payment.procedure_count)} · {formatCurrency(payment.total_amount)}
          </li>
        ))}
      </ul>
    </div>
  );
}
