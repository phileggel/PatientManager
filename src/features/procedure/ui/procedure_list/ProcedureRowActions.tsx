import { HandCoins, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useCacheStore } from "@/infra/cache/store";
import { useEditedPatientStore } from "@/infra/patient/editedPatientStore";
import { ActionMenu, IconButton, type MenuAction } from "@/ui/components";
import type { WriteOffAction } from "../../hooks/useProcedureWriteOff";
import type { ProcedureRow } from "../../model";
import { recordablePayment } from "../../shared/presenter";

/** What a row asks the page to do. */
export interface ProcedureRowHandlers {
  onEdit: (row: ProcedureRow) => void;
  onDelete: (id: string) => void;
  /** PRC-019 — the window that asks the date of its payment. */
  onRecordPayment: (row: ProcedureRow) => void;
  /** REF-010, REF-250 — the window that records a refund, or the one that links a refund. */
  onRefund: (row: ProcedureRow, window: "refund" | "link") => void;
  /** #597 — asks to write the row off (PRO-340) or to undo it (PRO-341). */
  onWriteOff: (row: ProcedureRow, action: WriteOffAction) => void;
}

interface ProcedureRowActionsProps extends ProcedureRowHandlers {
  row: ProcedureRow;
}

/** What may be done with a procedure, as the backend judged it, at the start of its row. */
export function ProcedureRowActions({
  row,
  onEdit,
  onDelete,
  onRecordPayment,
  onRefund,
  onWriteOff,
}: ProcedureRowActionsProps) {
  const { t } = useTranslation("procedure");
  const { t: to } = useTranslation("overpayment");
  const hasNoAccount = useCacheStore((state) => state.bankAccounts.length === 0);
  const editPatient = useEditedPatientStore((state) => state.open);
  const { patientId } = row;
  const key = row.id ?? row.rowId;

  const actions: MenuAction[] = [
    { id: "edit", label: t("action.edit_title"), onSelect: () => onEdit(row) },
    {
      id: "edit-patient",
      label: t("action.edit_patient"),
      isDisabled: !patientId,
      onSelect: () => patientId && editPatient(patientId),
    },
  ];
  if (row.actions.can_refund) {
    actions.push({
      id: "refund",
      label: to("action.refund"),
      // REF-070
      isDisabled: hasNoAccount,
      hint: hasNoAccount ? to("no_account_tooltip") : undefined,
      onSelect: () => onRefund(row, "refund"),
    });
  }
  if (row.actions.can_link) {
    actions.push({
      id: "link",
      label: to("action.link"),
      onSelect: () => onRefund(row, "link"),
    });
  }
  actions.push(
    row.writtenOffOn != null
      ? {
          id: "undo-write-off",
          label: t("action.undo_write_off.title"),
          isApart: true,
          onSelect: () => onWriteOff(row, "undo_write_off"),
        }
      : {
          id: "write-off",
          label: t("action.write_off.title"),
          isApart: true,
          isDisabled: !row.id || !row.actions.can_write_off,
          onSelect: () => onWriteOff(row, "write_off"),
        },
  );

  return (
    <div className="flex">
      <IconButton
        id={`procedure-record-payment-${key}`}
        variant="ghost"
        size="sm"
        shape="round"
        aria-label={t("action.record_payment.title")}
        icon={<HandCoins size={16} className="text-m3-primary" />}
        disabled={
          !recordablePayment(
            row.procedure.payment_status,
            row.procedure.expected_payment_method,
            row.procedure.billed_amount,
          )
        }
        onClick={() => onRecordPayment(row)}
      />
      <IconButton
        id={`procedure-delete-${key}`}
        variant="ghost"
        size="sm"
        shape="round"
        aria-label={t("action.delete_title")}
        icon={<Trash2 size={16} className="text-m3-error" />}
        disabled={!row.id || !row.actions.can_delete}
        onClick={() => row.id && onDelete(row.id)}
      />
      <ActionMenu id={`procedure-more-${key}`} label={t("action.more")} actions={actions} />
    </div>
  );
}
