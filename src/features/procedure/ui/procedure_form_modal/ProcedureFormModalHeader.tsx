import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { IconButton } from "@/ui/components";

export type ProcedureFormMode = "create" | "edit" | "view" | "overpaid" | "refund";

interface ProcedureFormModalHeaderProps {
  mode: ProcedureFormMode;
  onClose: () => void;
}

/** The title and the close button of the procedure window. */
export function ProcedureFormModalHeader({ mode, onClose }: ProcedureFormModalHeaderProps) {
  const { t } = useTranslation("procedure");
  const { t: tov } = useTranslation("overpayment");

  const title = (() => {
    if (mode === "create") return t("form.card_title");
    if (mode === "overpaid") return tov("modal.view_title");
    if (mode === "refund") return tov("modal.refund_view_title");
    if (mode === "view") return t("modal.view_title");
    return t("modal.title");
  })();

  return (
    <div className="flex items-center justify-between p-5">
      <h2 id="procedure-form-modal-title" className="text-xl font-semibold text-m3-on-surface">
        {title}
      </h2>
      <IconButton
        id="procedure-form-modal-header-close"
        variant="ghost"
        shape="round"
        size="sm"
        aria-label={t("modal.close_aria_label")}
        icon={<X size={18} />}
        onClick={onClose}
      />
    </div>
  );
}
