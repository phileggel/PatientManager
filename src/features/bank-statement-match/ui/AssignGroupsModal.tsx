import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { BankStatementCorrection, BankStatementLine } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { Button, ErrorNotice, IconButton, MessageRoom, ModalContainer } from "@/ui/components";
import { SegmentedControl } from "@/ui/components/segmented/SegmentedControl";
import { useFormatters } from "@/ui/format/formatters";
import { presentReconciliationError } from "../shared/reconciliationPresenter";
import { GroupCandidateRows } from "./CandidateList";
import { ProcedureCandidateList } from "./ProcedureCandidateList";
import { SelectionCover } from "./SelectionCover";
import { useCandidateChoice } from "./useCandidateChoice";
import { useSelectionCover } from "./useSelectionCover";

interface AssignGroupsModalProps {
  line: BankStatementLine;
  isOpen: boolean;
  /**
   * May resolve to the correction's success flag — the gold action awaits it
   * to post its two corrections in order and bails when the first is
   * rejected (BAS-064).
   */
  onSubmit: (correction: BankStatementCorrection) => void | boolean | Promise<void | boolean>;
  onCancel: () => void;
  /** Rejection message from the last correction attempt, shown inside the dialog. */
  errorText?: string | null;
  /** True while a recompute is in flight — action buttons are disabled (BAS-064). */
  isBusy?: boolean;
  /** Display window over the procedure pool, in days; the host
   * supplies the persisted setting. Omitted = no filtering. */
  procedureWindowDays?: number;
  /** Injected clock for the window filter (tests); defaults to the real one. */
  now?: Date;
}

/**
 * BAS-068/090/091/094/111/113 — assign 1..N settlement items to a line.
 *
 * One explicit scope selector drives the candidate source: groups of the
 * line's fund (default) or the fund's open procedures (offered only
 * for a linked line); never another fund (BAS-090). Switching scope
 * always clears the selection; group and procedure selections never mix
 * (BAS-113). If the selection would overflow the line amount (BAS-094) the
 * submit actions are disabled. Submitting an empty group selection is a valid
 * unassign / override (BAS-062).
 *
 * Footer per the 2026-07-31 wireframe review: « Rapprocher avec reliquat »
 * (left, warning tone — submits the assignment then acknowledges the
 * remainder, BAS-092) and Annuler / « Rapprocher » (right). The remainder
 * itself is informational text, never a button.
 */
export function AssignGroupsModal({
  line,
  isOpen,
  onSubmit,
  onCancel,
  errorText,
  isBusy = false,
  procedureWindowDays,
  now,
}: AssignGroupsModalProps) {
  const { t } = useTranslation("bank");
  const { formatCurrency, formatDate } = useFormatters();
  const choice = useCandidateChoice(line, procedureWindowDays, now);
  const { scope, selected, selectedGroupIds, selectedProcedureIds, visibleProcedures } = choice;

  const lineAmount = line.credit_line.amount;
  const { cover, isCurrent, error: coverError } = useSelectionCover(lineAmount, scope, selected);

  const assignmentCorrection = (): BankStatementCorrection =>
    scope === "procedures"
      ? { type: "AssignProcedures", line_id: line.line_id, procedure_ids: selectedProcedureIds }
      : { type: "AssignGroups", line_id: line.line_id, group_ids: selectedGroupIds };

  // The composition of the assignment and BAS-092 — two corrections, one
  // click; awaited so they are applied in order. A rejected assignment aborts
  // the composition: acknowledging against the unchanged prior draft would
  // resolve the line without the intended assignment (BAS-064).
  const submitWithRemainder = async () => {
    const ok = await onSubmit(assignmentCorrection());
    if (ok === false) return;
    await onSubmit({ type: "AcknowledgeRemainder", line_id: line.line_id });
  };

  // BAS-123B — leave the line aside: an empty assignment of the current scope,
  // then its whole amount acknowledged.
  const leaveAside = async () => {
    const empty: BankStatementCorrection =
      scope === "procedures"
        ? { type: "AssignProcedures", line_id: line.line_id, procedure_ids: [] }
        : { type: "AssignGroups", line_id: line.line_id, group_ids: [] };
    const ok = await onSubmit(empty);
    if (ok === false) return;
    await onSubmit({ type: "AcknowledgeRemainder", line_id: line.line_id });
  };

  // BAS-094 — nothing chosen, too much, or a cover not known: no assignment to send.
  const canSubmit = cover?.extent === "Short" || cover?.extent === "Exact";
  const fundName = useCacheStore((st) => st.funds).find((f) => f.id === line.fund_id)?.name;
  const buttonWidth = "w-48 shrink-0 whitespace-nowrap";

  return (
    <ModalContainer
      id="bank-statement-assign-groups-modal"
      isOpen={isOpen}
      onClose={onCancel}
      maxWidth="max-w-2xl"
      titleId="bank-statement-assign-groups-modal-title"
    >
      {/* #692 — the title holds the line: date – amount (bold) – label (fund). */}
      <div className="flex items-center justify-between border-b border-m3-outline/20 px-6 py-4">
        <div>
          <h2
            id="bank-statement-assign-groups-modal-title"
            className="text-base font-semibold text-m3-on-surface"
          >
            {t("reconciliation.assign_groups.title")}
          </h2>
          <p
            id="bank-statement-assign-groups-context"
            className="mt-0.5 text-sm text-m3-on-surface-variant"
          >
            {formatDate(line.credit_line.date)} –{" "}
            <span className="font-semibold text-m3-on-surface">{formatCurrency(lineAmount)}</span> –{" "}
            {line.credit_line.label}
            {fundName ? ` (${fundName})` : ""}
          </p>
        </div>
        <IconButton
          id="bank-statement-assign-groups-close"
          icon={<X size={20} />}
          variant="ghost"
          shape="round"
          onClick={onCancel}
          aria-label={t("statement.modal.close_aria")}
        />
      </div>

      <div className="flex flex-col gap-4 px-6 py-5">
        {/* Groups or procedures, both of the line's fund (BAS-090A). */}
        <SegmentedControl
          id="bank-statement-assign-groups-scope"
          label={t("reconciliation.assign_groups.scope_label")}
          options={[
            { value: "fund", label: t("reconciliation.assign_groups.scope_fund") },
            ...(choice.canUseProcedures
              ? [
                  {
                    value: "procedures" as const,
                    label: t("reconciliation.assign_groups.scope_procedures"),
                  },
                ]
              : []),
          ]}
          value={scope}
          onChange={choice.switchScope}
        />

        {/* The candidate list is the dialog's only scrollable region, five rows tall (#692). */}
        <div
          id="bank-statement-assign-groups-scrollzone"
          className="custom-scrollbar max-h-60 min-h-0 overflow-y-auto pr-1"
        >
          {scope === "procedures" ? (
            visibleProcedures.length === 0 && line.candidate_procedures.length > 0 ? (
              // Every open procedure is older than the window.
              <p
                id="bank-statement-assign-groups-procedures-windowed-empty"
                className="text-sm text-m3-on-surface-variant"
              >
                {t("reconciliation.assign_groups.window_empty", { days: procedureWindowDays })}
              </p>
            ) : (
              <ProcedureCandidateList
                candidates={visibleProcedures}
                idPrefix="bank-statement-assign-groups"
                selected={selectedProcedureIds}
                onToggle={choice.toggleProcedure}
              />
            )
          ) : (
            <GroupCandidateRows
              candidates={line.candidate_groups}
              idPrefix="bank-statement-assign-groups"
              selected={selectedGroupIds}
              onToggle={choice.toggleGroup}
            />
          )}
        </div>
        {scope === "procedures" &&
          !choice.showOlderProcedures &&
          visibleProcedures.length < line.candidate_procedures.length && (
            <button
              type="button"
              id="bank-statement-assign-groups-show-older"
              onClick={choice.revealOlderProcedures}
              className="self-start text-sm font-medium text-m3-primary hover:underline"
            >
              {t("reconciliation.assign_groups.show_older", { days: procedureWindowDays })}
            </button>
          )}

        <SelectionCover cover={cover} lineAmount={lineAmount} />

        {coverError && (
          <ErrorNotice id="bank-statement-assign-groups-cover-error" variant="text">
            {t(presentReconciliationError(coverError).key)}
          </ErrorNotice>
        )}
        {errorText && (
          <ErrorNotice id="bank-statement-assign-groups-error" variant="text">
            {errorText}
          </ErrorNotice>
        )}
      </div>

      <MessageRoom />

      {/* #692 — one filled action; every button one width. */}
      <div className="flex items-center justify-between gap-3 border-t border-m3-outline/20 bg-m3-surface-container-low px-6 py-4">
        <Button
          id="bank-statement-assign-groups-leave-aside"
          variant="outline"
          className={buttonWidth}
          disabled={isBusy}
          onClick={() => void leaveAside()}
        >
          {t("reconciliation.assign_groups.leave_aside")}
        </Button>
        <div className="flex items-center gap-3">
          <Button
            id="bank-statement-assign-groups-cancel"
            variant="ghost"
            className={buttonWidth}
            onClick={onCancel}
          >
            {t("reconciliation.assign_groups.cancel")}
          </Button>
          <Button
            id="bank-statement-assign-groups-submit"
            variant="primary"
            className={buttonWidth}
            disabled={isBusy || !isCurrent || !canSubmit}
            loading={isBusy}
            onClick={() =>
              void (cover?.extent === "Short"
                ? submitWithRemainder()
                : onSubmit(assignmentCorrection()))
            }
          >
            {cover?.extent === "Short"
              ? t("reconciliation.assign_groups.submit_with_remainder")
              : t("reconciliation.assign_groups.submit")}
          </Button>
        </div>
      </div>
    </ModalContainer>
  );
}
