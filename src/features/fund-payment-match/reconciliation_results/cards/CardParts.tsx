/**
 * Shared rendering primitives used across all reconciliation issue cards.
 * PdfLineDate, PdfSummary, IssueChip, ResolvedBadge, CardDivider.
 */

import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { NormalizedPdfLine } from "@/bindings";
import { Tag } from "@/ui/components/tag/Tag";
import { useFormatters } from "@/ui/format/formatters";

// ─── Procedure date of a PDF line ─────────────────────────────────────────────

/** One date, or both ends of a period. */
export function PdfLineDate({ line }: { line: NormalizedPdfLine }) {
  const { t } = useTranslation("fund-payment-match");
  const { formatDate } = useFormatters();
  if (!line.is_period) return formatDate(line.procedure_start_date);
  return t("format.date_period", {
    start: formatDate(line.procedure_start_date),
    end: formatDate(line.procedure_end_date),
  });
}

// ─── PDF summary row ──────────────────────────────────────────────────────────

export function PdfSummary({ line }: { line: NormalizedPdfLine }) {
  const { t } = useTranslation("fund-payment-match");
  const { formatCurrency } = useFormatters();
  return (
    <div className="rounded-lg bg-m3-surface-container-low px-4 py-3 space-y-1">
      <p className="text-[11px] font-semibold text-m3-primary uppercase tracking-wide">
        {t("results.pdf.label")}
      </p>
      <div className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-m3-on-surface">
        <span>
          <span className="text-m3-on-surface-variant text-xs">{t("results.pdf.patient")} </span>
          <span className="font-medium">{line.patient_name}</span>
        </span>
        <span>
          <span className="text-m3-on-surface-variant text-xs">{t("results.pdf.ssn")} </span>
          <span className="font-medium">{line.ssn}</span>
        </span>
        <span>
          <span className="text-m3-on-surface-variant text-xs">{t("results.pdf.date")} </span>
          <span className="font-medium">
            <PdfLineDate line={line} />
          </span>
        </span>
        <span>
          <span className="text-m3-on-surface-variant text-xs">{t("results.pdf.amount")} </span>
          <span className="font-semibold text-m3-primary">{formatCurrency(line.amount)}</span>
        </span>
        <span>
          <span className="text-m3-on-surface-variant text-xs">{t("results.pdf.fund")} </span>
          <span className="font-medium">{line.fund_name}</span>
        </span>
      </div>
    </div>
  );
}

// ─── Issue type chip ──────────────────────────────────────────────────────────

/** #692 — an open anomaly needs an action: orange, a blocking one included. */
export function IssueChip({ label }: { label: string }) {
  return <Tag tone="action">{label}</Tag>;
}

// ─── Title of a list of choices ───────────────────────────────────────────────

export function CardDivider({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-center gap-2 text-xs text-m3-on-surface-variant">
      <div className="flex-1 border-t border-m3-outline/20" />
      <span>{children}</span>
      <div className="flex-1 border-t border-m3-outline/20" />
    </div>
  );
}

// ─── Resolved badge ───────────────────────────────────────────────────────────

export function ResolvedBadge({ label }: { label: string }) {
  return <Tag tone="done">{label}</Tag>;
}
