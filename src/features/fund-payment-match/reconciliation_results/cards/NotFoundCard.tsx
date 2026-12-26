/**
 * NotFoundCard - Issue card for PDF lines with no matching procedure in the database.
 *
 * Actions:
 * - Create a new procedure (default)
 * - Split the line into several procedures (PDM-070 to PDM-079)
 * - Link to a nearby existing procedure (if nearby_candidates available and not yet linked),
 *   confirmed first when another patient holds the line's SSN (FPA-247); what differs is then
 *   settled in place of the other actions (PDM-022)
 * - For a negative line, link to the procedure it takes back (FPA-241)
 *
 * Sources: acceptedKeys, autoCorrections (parent correction state), onAcceptCorrection callback.
 */

import { Plus, Split } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  AutoCorrection,
  LineRefundSources,
  LineSsnHolder,
  NormalizedPdfLine,
  NotFoundCandidate,
} from "@/bindings";
import { Button } from "@/ui/components/button";
import {
  asMatch,
  buildLinkProcedureCorrection,
  buildLinkProcedureKey,
  buildNotFoundCorrection,
  buildNotFoundKey,
  buildRefundLinkCorrection,
  buildRefundLinkKey,
  buildSplitCorrection,
  linkedCandidate,
  openDifferences,
} from "../../shared/correctionPresenter";
import { chosenRefundSource } from "../../shared/refundSourcePresenter";
import { IssueChip, PdfSummary, ResolvedBadge } from "./CardParts";
import { ChosenRefundSource } from "./ChosenRefundSource";
import { DifferenceActions } from "./DifferenceActions";
import { LinkConfirmation } from "./LinkConfirmation";
import { NearbyProcedures } from "./NearbyProcedures";
import { ProcedureComparison } from "./ProcedureComparison";
import { RefundSourceChoices } from "./RefundSourceChoices";
import { SplitEditor } from "./SplitEditor";

interface NotFoundCardProps {
  line: NormalizedPdfLine;
  nearbyCandidates: NotFoundCandidate[];
  /** Who holds the line's SSN; null for nobody. */
  ssnHolder: LineSsnHolder | null;
  /** What a negative line may take back, without the sources of other lines (REF-251). */
  refundSources: LineRefundSources;
  acceptedKeys: Set<string>;
  autoCorrections: Map<string, AutoCorrection>;
  onAcceptCorrection: (key: string, correction: AutoCorrection) => void;
  /** Drops the link and what was chosen for it (PDM-023). */
  onUnlink: () => void;
  /** Tells the parent whether the split editor (PDM-070) or the link's confirmation is open. */
  onBusyChange?: (open: boolean) => void;
}

export function NotFoundCard({
  line,
  nearbyCandidates,
  ssnHolder,
  refundSources,
  acceptedKeys,
  autoCorrections,
  onAcceptCorrection,
  onUnlink,
  onBusyChange,
}: NotFoundCardProps) {
  const [splitting, setSplitting] = useState(false);
  const [toConfirm, setToConfirm] = useState<NotFoundCandidate | null>(null);
  const { t } = useTranslation("fund-payment-match");

  const createKey = buildNotFoundKey(line);
  const isCreateAccepted = acceptedKeys.has(createKey);
  const linked = linkedCandidate(line, nearbyCandidates, acceptedKeys);
  const linkedMatch = linked && asMatch(linked);
  const isSettling =
    linkedMatch !== undefined && openDifferences(linkedMatch, acceptedKeys).length > 0;
  const isNegative = line.amount < 0;
  const linkedSource = chosenRefundSource(line, refundSources, autoCorrections);
  const isResolved =
    isCreateAccepted || (linked !== undefined && !isSettling) || linkedSource !== undefined;
  // A card linked, or resolved another way (Enter, the global auto-correction), closes what
  // it opened.
  const isChosen = isResolved || isSettling;
  useEffect(() => {
    if (!isChosen) return;
    setSplitting(false);
    setToConfirm(null);
  }, [isChosen]);
  const isBusy = splitting || toConfirm !== null;
  useEffect(() => {
    onBusyChange?.(isBusy);
    return () => onBusyChange?.(false);
  }, [isBusy, onBusyChange]);
  const link = (candidate: NotFoundCandidate) =>
    onAcceptCorrection(
      buildLinkProcedureKey(line.line_index, candidate.procedure_id),
      buildLinkProcedureCorrection(candidate, line),
    );
  const accepted = autoCorrections.get(createKey);
  // PDM-099: an accepted split says how many procedures it will create.
  const createLabel = accepted?.SplitIntoProcedures
    ? t("split.will_create", { count: accepted.SplitIntoProcedures.parts.length })
    : t("results.action.will_create");

  return (
    <div className="m3-card-elevated space-y-4">
      <div className="flex items-start justify-between gap-3">
        <IssueChip
          label={t(isNegative ? "results.issue_type.taken_back" : "results.issue_type.not_found")}
        />
        {isResolved && (
          <ResolvedBadge label={isCreateAccepted ? createLabel : t("results.action.linked")} />
        )}
      </div>

      <PdfSummary line={line} />

      {linkedSource && <ChosenRefundSource source={linkedSource} />}

      {linkedMatch && linkedMatch.anomalies.length > 0 && (
        <ProcedureComparison
          pdfLine={line}
          procedure={linkedMatch}
          acceptedKeys={acceptedKeys}
          linkedPatient={linked.patient_name}
        />
      )}
      {linkedMatch && isSettling && (
        <div className="space-y-2">
          <DifferenceActions
            pdfLine={line}
            procedure={linkedMatch}
            acceptedKeys={acceptedKeys}
            onAcceptCorrection={onAcceptCorrection}
          />
          <div className="flex justify-end">
            <Button
              id={`fund-payment-match-not-found-${line.line_index}-unlink`}
              variant="outline"
              size="sm"
              onClick={onUnlink}
            >
              {t("results.action.unlink")}
            </Button>
          </div>
        </div>
      )}

      {!isChosen && splitting && (
        <SplitEditor
          line={line}
          onAccept={(parts) => {
            onAcceptCorrection(createKey, buildSplitCorrection(line, parts));
            setSplitting(false);
          }}
          onCancel={() => setSplitting(false)}
        />
      )}

      {!isChosen && !splitting && (
        <div className="space-y-2 pt-1">
          {isNegative && (
            <RefundSourceChoices
              lineIndex={line.line_index}
              sources={refundSources}
              onLink={(source) =>
                onAcceptCorrection(
                  buildRefundLinkKey(line),
                  buildRefundLinkCorrection(line, source),
                )
              }
            />
          )}
          <div className="flex items-center justify-end gap-3 bg-m3-surface-container-low rounded-lg px-3 py-2.5">
            <Button
              id={`fund-payment-match-split-${line.line_index}-open`}
              variant="outline"
              size="sm"
              icon={<Split size={13} />}
              onClick={() => setSplitting(true)}
            >
              {t("split.action")}
            </Button>
            <Button
              id={`fund-payment-match-not-found-${line.line_index}-create`}
              variant={refundSources.exact.length > 0 ? "outline" : "primary"}
              size="sm"
              icon={<Plus size={13} />}
              onClick={() => onAcceptCorrection(createKey, buildNotFoundCorrection(line))}
            >
              {t(isNegative ? "results.action.create_unlinked" : "results.action.create")}
            </Button>
          </div>

          {nearbyCandidates.length > 0 && (
            <NearbyProcedures
              lineIndex={line.line_index}
              candidates={nearbyCandidates}
              onLink={(candidate) =>
                candidate.is_other_patients ? setToConfirm(candidate) : link(candidate)
              }
            />
          )}
        </div>
      )}

      {ssnHolder && toConfirm && (
        <LinkConfirmation
          lineIndex={line.line_index}
          ssnHolder={ssnHolder}
          candidate={toConfirm}
          onConfirm={() => link(toConfirm)}
          onCancel={() => setToConfirm(null)}
        />
      )}
    </div>
  );
}
