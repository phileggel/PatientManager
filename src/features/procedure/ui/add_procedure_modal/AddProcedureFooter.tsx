import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components";

interface AddProcedureFooterProps {
  loading: boolean;
  onAddAndClose: () => void;
  onClose: () => void;
}

/** The buttons of the window that adds a procedure. The last one is the form's: Enter presses it. */
export function AddProcedureFooter({ loading, onAddAndClose, onClose }: AddProcedureFooterProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");

  return (
    <div className="flex gap-3 p-5 bg-m3-surface-container-low">
      <Button
        id="procedure-form-modal-close"
        variant="secondary"
        onClick={onClose}
        disabled={loading}
        className="flex-1"
      >
        {tc("action.close")}
      </Button>
      <Button
        id="procedure-form-modal-add-close"
        variant="outline"
        onClick={onAddAndClose}
        disabled={loading}
        className="flex-1"
      >
        {t("action.add_and_close")}
      </Button>
      <Button
        id="procedure-form-modal-add"
        type="submit"
        form="procedure-form"
        variant="primary"
        loading={loading}
        className="flex-1"
      >
        {t("action.add_and_continue")}
      </Button>
    </div>
  );
}
