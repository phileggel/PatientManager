import { useTranslation } from "react-i18next";
import type { LineSsnHolder, NotFoundCandidate } from "@/bindings";
import { ConfirmationDialog } from "@/ui/components/modal/Dialog";
import { linkConfirmTexts } from "../../shared/linkConfirmPresenter";

interface LinkConfirmationProps {
  lineIndex: number;
  ssnHolder: LineSsnHolder;
  candidate: NotFoundCandidate;
  onConfirm: () => void;
  onCancel: () => void;
}

/** Asks before a line is linked to the procedure of a patient other than its SSN's (FPA-247). */
export function LinkConfirmation({
  lineIndex,
  ssnHolder,
  candidate,
  onConfirm,
  onCancel,
}: LinkConfirmationProps) {
  const { t } = useTranslation("fund-payment-match");
  const { holder, effect } = linkConfirmTexts(ssnHolder, candidate);

  return (
    <ConfirmationDialog
      id={`fund-payment-match-not-found-${lineIndex}-link-confirm`}
      isOpen
      onCancel={onCancel}
      onConfirm={onConfirm}
      title={t("results.link_confirm.title")}
      message={`${t(holder.key, { name: holder.name })} ${t(effect.key, { name: effect.name })}`}
      confirmLabel={t("results.action.link")}
      cancelLabel={t("common:action.cancel")}
    />
  );
}
