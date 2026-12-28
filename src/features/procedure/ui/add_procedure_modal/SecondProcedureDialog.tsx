import { useTranslation } from "react-i18next";
import type { Fund, ProcedureStatus } from "@/bindings";
import { Button, Dialog } from "@/ui/components";
import { toEuros } from "@/ui/format/amount";
import { useFormatters } from "@/ui/format/formatters";
import { StatusLabel } from "../procedure_list/StatusLabel";
import { BACK_TO_ENTRY_ID } from "./useAddProcedureModal";

interface SecondProcedureDialogProps {
  patient: string;
  date: string;
  /** The procedures the patient has on that day. */
  recorded: {
    id: string;
    type: string;
    amount: number;
    fund: Fund | null;
    status: ProcedureStatus;
  }[];
  onBack: () => void;
  onConfirm: () => void;
}

/** PRO-350 — asks before a patient's second procedure on one day, and shows those recorded. */
export function SecondProcedureDialog({
  patient,
  date,
  recorded,
  onBack,
  onConfirm,
}: SecondProcedureDialogProps) {
  const { t } = useTranslation("procedure");
  const { formatEuros, formatDate } = useFormatters();

  return (
    <Dialog
      id="procedure-form-second-dialog"
      isOpen
      onClose={onBack}
      title={t("second.title")}
      maxWidth="max-w-lg"
      actions={
        <>
          <Button id={BACK_TO_ENTRY_ID} variant="secondary" onClick={onBack}>
            {t("second.back")}
          </Button>
          <Button id="procedure-form-second-confirm" variant="primary" onClick={onConfirm}>
            {t("second.confirm")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-sm text-m3-on-surface-variant leading-relaxed">
          {t("second.intro", { count: recorded.length, patient, date: formatDate(date) })}
        </p>
        <ul className="flex flex-col gap-2">
          {recorded.map(({ id, type, amount, fund, status }) => (
            <li
              key={id}
              id={`procedure-form-second-${id}`}
              className="flex flex-col gap-0.5 rounded-xl bg-m3-surface-container-high p-4"
            >
              <span className="text-sm font-medium text-m3-on-surface">
                {t("second.procedure", { type, amount: formatEuros(toEuros(amount)) })}
              </span>
              <span className="text-xs text-m3-on-surface-variant">
                {fund
                  ? t("second.fund", { code: fund.fund_identifier, name: fund.name })
                  : t("second.no_fund")}
              </span>
              <span className="text-xs text-m3-on-surface-variant">
                <StatusLabel status={status} />
              </span>
            </li>
          ))}
        </ul>
      </div>
    </Dialog>
  );
}
