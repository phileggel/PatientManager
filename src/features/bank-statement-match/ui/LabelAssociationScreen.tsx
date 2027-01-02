import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { BankStatementCorrection, BankStatementReconciliation, LabelRow } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { ErrorNotice, MessageRoom } from "@/ui/components";
import { Button, TextButton } from "@/ui/components/button";
import { ComboboxField } from "@/ui/components/field/ComboboxField";
import { Switch } from "@/ui/components/switch/Switch";
import { Tag, type TagTone } from "@/ui/components/tag/Tag";
import { useFormatters } from "@/ui/format/formatters";
import {
  type LabelOrigin,
  labelSlug,
  presentLabelOrigins,
} from "../shared/reconciliationPresenter";

const ORIGIN_TONE: Record<LabelOrigin, TagTone> = {
  known: "done",
  new: "new",
  todo: "action",
  rejected: "aside",
};

interface LabelAssociationScreenProps {
  reconciliation: BankStatementReconciliation;
  /** The draft before any correction: its links are the saved ones. */
  initialReconciliation: BankStatementReconciliation | null;
  isBusy: boolean;
  /** Rejection message from the last correction attempt. */
  errorText?: string | null;
  onApplyCorrection: (correction: BankStatementCorrection) => Promise<boolean>;
  onContinue: () => void;
  onCancel: () => void;
  /** Each label's fund (or null when rejected) when the matching step was left;
   *  null on the way in — back from the matching, the primary action returns there. */
  linksAtMatching: ReadonlyMap<string, string | null> | null;
}

/**
 * #692, step 2 — the labels of this import: a switch that rejects, a
 * searchable fund field of one width, the row on one line with its notes under
 * it, a tag for where its link comes from. A link changed on return from the
 * matching says its lines start again (BAS-066B).
 */
export function LabelAssociationScreen({
  reconciliation,
  initialReconciliation,
  isBusy,
  errorText,
  onApplyCorrection,
  onContinue,
  onCancel,
  linksAtMatching,
}: LabelAssociationScreenProps) {
  const isBackFromMatching = linksAtMatching !== null;
  const { t } = useTranslation("bank");
  const { formatCurrency } = useFormatters();
  const funds = useCacheStore((state) => state.funds);
  const rows = reconciliation.label_rows;
  const savedFundIds = new Map(
    initialReconciliation?.label_rows.map((row) => [row.label, row.fund_id]),
  );
  // A rejected label switched back on stays to link until a fund is picked.
  const [reopened, setReopened] = useState<string[]>([]);

  const link = (row: LabelRow, fundId: string) => {
    setReopened((current) => current.filter((label) => label !== row.label));
    void onApplyCorrection({
      type: "LinkFund",
      bank_label: row.label,
      assignment: { type: "Fund", fund_id: fundId },
    });
  };

  const toggleRejected = (row: LabelRow, rejected: boolean) => {
    if (rejected) {
      setReopened((current) => current.filter((label) => label !== row.label));
      void onApplyCorrection({
        type: "LinkFund",
        bank_label: row.label,
        assignment: { type: "Rejected" },
      });
      return;
    }
    setReopened((current) => [...current, row.label]);
  };

  const { origins, counts, allDecided } = presentLabelOrigins(rows, savedFundIds, reopened);

  return (
    <div className="flex flex-col flex-1 gap-3 min-h-0">
      <div className="flex items-center justify-between gap-3">
        <h2
          id="bank-statement-label-association-title"
          className="text-base font-semibold text-m3-on-surface"
        >
          {t("label_association.title")}
        </h2>
        <span
          id="bank-statement-label-association-counter"
          className="text-xs text-m3-on-surface-variant"
        >
          {t("label_association.counter.known", { count: counts.known })} ·{" "}
          {t("label_association.counter.new", { count: counts.new })} ·{" "}
          <span
            className={
              counts.todo > 0 ? "font-semibold text-[var(--color-snackbar-warning-text)]" : ""
            }
          >
            {t("label_association.counter.todo", { count: counts.todo })}
          </span>{" "}
          · {t("label_association.counter.rejected", { count: counts.rejected })}
        </span>
      </div>

      <div
        id="bank-statement-label-association-scrollzone"
        className="flex flex-col flex-1 gap-3 min-h-0 overflow-y-auto pr-1"
      >
        {rows.map((row, index) => {
          const origin = origins[index] ?? "todo";
          const slug = labelSlug(row.label);
          const suggestedFundId = row.suggested_fund_id;
          const rejected = origin === "rejected";
          const linkAtMatching = linksAtMatching?.get(row.label);
          const currentLink = row.is_rejected ? null : row.fund_id;
          const changedSinceMatching =
            isBackFromMatching && linkAtMatching !== undefined && linkAtMatching !== currentLink;
          return (
            <div
              key={row.label}
              id={`bank-statement-label-association-row-${slug}`}
              className={`rounded-xl border border-m3-outline/20 px-4 py-2.5 ${rejected ? "bg-m3-surface-container-low" : ""}`}
            >
              <div className="grid grid-cols-[minmax(0,1fr)_max-content_30ch_7rem] items-center gap-x-4">
                <div className="flex min-w-0 flex-col">
                  <span
                    id={`bank-statement-label-association-label-${slug}`}
                    title={row.label}
                    className={`truncate italic ${rejected ? "text-m3-on-surface-variant/70 line-through" : "text-m3-on-surface-variant"}`}
                  >
                    {row.label}
                  </span>
                  <span className="whitespace-nowrap text-xs text-m3-on-surface-variant">
                    {t("label_association.line_count", { count: row.line_count })} ·{" "}
                    {formatCurrency(row.total_amount)}
                  </span>
                </div>
                <Switch
                  id={`bank-statement-label-association-ignore-${slug}`}
                  checked={rejected}
                  onChange={(next) => toggleRejected(row, next)}
                  label={t("label_association.ignore")}
                  disabled={isBusy}
                />
                <div className={`min-w-0 ${rejected ? "opacity-40" : ""}`}>
                  <ComboboxField
                    id={`bank-statement-label-association-fund-${slug}`}
                    label={t("label_association.field_label", { label: row.label })}
                    hideLabel
                    items={funds}
                    displayKey="name"
                    idKey="id"
                    searchKeys={["fund_identifier", "name"]}
                    value={origin === "todo" || rejected ? "" : (row.fund_id ?? "")}
                    onChange={(fundId) => link(row, fundId)}
                    placeholder={t("label_association.search_placeholder")}
                    disabled={isBusy || rejected}
                  />
                </div>
                <Tag
                  id={`bank-statement-label-association-chip-${slug}`}
                  tone={ORIGIN_TONE[origin]}
                >
                  {t(`label_association.chip.${origin}`)}
                </Tag>

                {origin === "todo" && suggestedFundId && (
                  <TextButton
                    id={`bank-statement-label-association-suggestion-${slug}`}
                    onClick={() => link(row, suggestedFundId)}
                    disabled={isBusy}
                    className="col-start-3 mt-1 self-start justify-self-start"
                  >
                    {t("label_association.suggestion", { name: row.suggested_fund_name })}
                  </TextButton>
                )}
                {rejected && (
                  <p className="col-span-full mt-2 text-xs text-m3-on-surface-variant">
                    {t("label_association.rejected_note")}
                  </p>
                )}
                {changedSinceMatching && (
                  <p
                    id={`bank-statement-label-association-changed-${slug}`}
                    className="col-span-full mt-2 text-xs text-m3-tertiary"
                  >
                    {t("label_association.changed_note", { count: row.line_count })}
                  </p>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {errorText && (
        <ErrorNotice id="bank-statement-label-association-error" variant="text">
          {errorText}
        </ErrorNotice>
      )}

      <MessageRoom className="" />
      <div className="flex items-center justify-between gap-3 border-t border-m3-outline/20 pt-4">
        <Button id="bank-statement-label-association-cancel" variant="outline" onClick={onCancel}>
          {t("label_association.cancel_all")}
        </Button>
        <Button
          id="bank-statement-label-association-continue"
          variant="primary"
          disabled={isBusy || !allDecided}
          onClick={onContinue}
        >
          {isBackFromMatching
            ? t("label_association.back_to_matching")
            : t("label_association.continue")}
        </Button>
      </div>
    </div>
  );
}
