import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components";
import { StatementCopyDialog } from "./StatementCopyDialog";
import { useStatementCopy } from "./useStatementCopy";

interface StatementCopySectionProps {
  /** The dialog is busy with an export or a restore. */
  disabled: boolean;
}

/** The section of the database backup window that copies a statement for support (ASC). */
export function StatementCopySection({ disabled }: StatementCopySectionProps) {
  const { t } = useTranslation("statement-copy");
  const { isPreparing, isSaving, view, saveErrorKey, choose, save, close } = useStatementCopy();

  return (
    <div className="flex flex-col gap-3">
      <div>
        <h3 className="text-base font-medium text-m3-on-surface">{t("title")}</h3>
        <p className="mt-1 text-sm text-m3-on-surface-variant leading-relaxed">
          {t("description")}
        </p>
      </div>
      <div className="flex justify-end">
        <Button
          id="statement-copy-choose"
          variant="secondary"
          onClick={choose}
          loading={isPreparing}
          disabled={disabled || isPreparing}
        >
          {t("choose")}
        </Button>
      </div>
      {view && (
        <StatementCopyDialog
          view={view}
          isSaving={isSaving}
          saveErrorKey={saveErrorKey}
          onSave={save}
          onClose={close}
        />
      )}
    </div>
  );
}
