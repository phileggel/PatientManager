import { useTranslation } from "react-i18next";
import type { SheetsToImport } from "@/bindings";
import { Button, Dialog, ErrorNotice } from "@/ui/components";

interface DeletionConfirmationDialogProps {
  /** What the import would delete; null when nothing is asked. */
  deletion: SheetsToImport | null;
  /** Why it is asked again, when it is. */
  refusal: string | null;
  onCancel: () => void;
  onConfirm: () => void;
}

/** EXI-174 — asks before an import deletes recorded procedures, month by month. */
export function DeletionConfirmationDialog({
  deletion,
  refusal,
  onCancel,
  onConfirm,
}: DeletionConfirmationDialogProps) {
  const { t } = useTranslation("excel-import");
  if (deletion === null) return null;

  return (
    <Dialog
      id="excel-import-deletion-confirmation"
      isOpen
      onClose={onCancel}
      title={t("deletion.title", { count: deletion.procedures_to_delete })}
      actions={
        <>
          <Button id="excel-import-deletion-cancel" variant="secondary" onClick={onCancel}>
            {t("common:action.cancel")}
          </Button>
          <Button id="excel-import-deletion-confirm" variant="danger" onClick={onConfirm}>
            {t("deletion.confirm")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 text-sm leading-relaxed">
        {refusal !== null && (
          <ErrorNotice id="excel-import-deletion-refusal">{refusal}</ErrorNotice>
        )}
        <p>{t("deletion.months")}</p>
        <ul className="flex flex-col gap-1 rounded-xl bg-m3-surface-container-high p-4 text-m3-on-surface">
          {deletion.sheets
            .filter((sheet) => sheet.procedures_to_delete > 0)
            .map(({ sheet, procedures_to_delete }) => (
              <li key={sheet} className="flex justify-between">
                <span>{t(`sheet_selection.sheets.${sheet}`)}</span>
                <span>{t("deletion.procedures", { count: procedures_to_delete })}</span>
              </li>
            ))}
        </ul>
        <p>{t("deletion.final")}</p>
      </div>
    </Dialog>
  );
}
