import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { IconButton } from "@/ui/components";

interface ProcedureFormModalHeaderProps {
  title: string;
  onClose: () => void;
}

/** The title and the close button of the procedure window. */
export function ProcedureFormModalHeader({ title, onClose }: ProcedureFormModalHeaderProps) {
  const { t } = useTranslation("procedure");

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
