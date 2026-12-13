/**
 * ChosenRefundSource - The source chosen for a negative line, and what the validation
 * makes of it (FPA-241).
 */

import { useTranslation } from "react-i18next";
import type { LineRefundSource } from "@/bindings";
import { useFormatters } from "@/ui/format/formatters";

export function ChosenRefundSource({ source }: { source: LineRefundSource }) {
  const { t } = useTranslation("fund-payment-match");
  const { formatCurrency, formatDate } = useFormatters();
  return (
    <div className="rounded-lg bg-m3-surface-container-low px-4 py-3 space-y-1 text-sm">
      <p className="text-[11px] font-semibold text-m3-primary uppercase tracking-wide">
        {t("overpayment:link.source")}
      </p>
      <p className="text-m3-on-surface">
        <span className="font-medium">{source.patient_name ?? "—"}</span>
        {" · "}
        {t("results.taken_back.chosen", {
          date: formatDate(source.procedure_date),
          amount: formatCurrency(source.received_amount),
        })}
      </p>
      <p className="text-xs text-m3-on-surface-variant">{t("results.taken_back.outcome")}</p>
    </div>
  );
}
