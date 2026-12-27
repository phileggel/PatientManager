import { useTranslation } from "react-i18next";
import type { LineCover } from "@/bindings";
import { useFormatters } from "@/ui/format/formatters";

const TONES = { Nothing: "none", Short: "short", Exact: "exact", Over: "over" } as const;

interface SelectionCoverProps {
  /** `null` while unknown. */
  cover: LineCover | null;
  lineAmount: number;
}

/** BAS-091 — the cover: green when exact, orange with the remainder stated when short. */
export function SelectionCover({ cover, lineAmount }: SelectionCoverProps) {
  const { t } = useTranslation("bank");
  const { formatCurrency } = useFormatters();
  const tone = TONES[cover?.extent ?? "Nothing"];
  const covered = cover?.covered_amount ?? 0;

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between text-sm">
        <span className="text-m3-on-surface-variant">
          {t("reconciliation.assign_groups.covered")}
        </span>
        <output
          id="bank-statement-assign-groups-balance"
          className="font-semibold tabular-nums text-m3-on-surface"
        >
          {t("reconciliation.assign_groups.covered_of", {
            covered: cover === null ? "—" : formatCurrency(covered),
            total: formatCurrency(lineAmount),
          })}
        </output>
      </div>
      <div className="h-2 w-full overflow-hidden rounded-full bg-m3-surface-container-highest">
        <div
          id="bank-statement-assign-groups-cover-bar"
          data-tone={tone}
          className={`h-full rounded-full ${tone === "exact" ? "bg-[var(--color-snackbar-success-text)]" : tone === "over" ? "bg-m3-error" : "bg-[var(--color-snackbar-warning-text)]"}`}
          style={{
            width: `${lineAmount > 0 ? Math.min(100, Math.round((covered / lineAmount) * 100)) : 0}%`,
          }}
        />
      </div>
      {/* BAS-094 — a selection above the amount says so; the action stays off. */}
      {cover?.extent === "Over" && (
        <p
          id="bank-statement-assign-groups-overflow-info"
          className="rounded-lg bg-m3-error-container px-3 py-2 text-sm text-m3-on-error-container"
        >
          {t("reconciliation.assign_groups.overflow_note", {
            amount: formatCurrency(cover.gap_amount),
          })}
        </p>
      )}
      {cover?.extent === "Short" && (
        <p
          id="bank-statement-assign-groups-remainder-info"
          className="rounded-lg bg-m3-warning-container px-3 py-2 text-sm text-m3-on-warning-container"
        >
          {t("reconciliation.assign_groups.remainder_note", {
            amount: formatCurrency(cover.gap_amount),
          })}
        </p>
      )}
    </div>
  );
}
