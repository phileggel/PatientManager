import { X } from "lucide-react";
import { useId } from "react";
import { useTranslation } from "react-i18next";
import { MessageRoom } from "./MessageRoom";
import { ModalContainer } from "./ModalContainer";

interface FormModalProps {
  /** Stable id forwarded to the dialog root; F25. */
  id: string;
  isOpen: boolean;
  onClose: () => void;
  title: string;
  children: React.ReactNode;
  footer?: React.ReactNode;
  maxWidth?: "max-w-md" | "max-w-2xl" | "max-w-3xl";
  maxHeight?: "max-h-[80vh]" | "max-h-[90vh]";
}

/**
 * FormModal: Header-Content-Footer pattern for forms
 *
 * Use this for forms with 4+ fields or complex layouts that need:
 * - Fixed header with title and close button
 * - Scrollable content area for form fields
 * - Fixed footer for action buttons
 *
 * Best for:
 * - Medium forms (4-6 fields) like the Excel import's CreateProcedureTypeModal
 * - Complex forms (7+ fields with sections) like ProcedureFormModal
 */
export function FormModal({
  id,
  isOpen,
  onClose,
  title,
  children,
  footer,
  maxWidth = "max-w-md",
  maxHeight = "max-h-[90vh]",
}: FormModalProps) {
  const { t } = useTranslation("common");
  const titleId = useId();
  return (
    <ModalContainer
      id={id}
      isOpen={isOpen}
      onClose={onClose}
      maxWidth={maxWidth}
      maxHeight={maxHeight}
      titleId={titleId}
    >
      {/* Header */}
      <div className="flex items-center justify-between p-6 border-b border-m3-outline-variant">
        <h2 id={titleId} className="text-lg font-semibold text-m3-on-surface">
          {title}
        </h2>
        <button
          id={`${id}-close`}
          type="button"
          onClick={onClose}
          aria-label={t("action.close")}
          className="p-1 hover:bg-m3-on-surface/5 rounded transition-colors"
        >
          <X size={20} className="text-m3-on-surface-variant" />
        </button>
      </div>

      {/* Content */}
      <div className="min-h-0 flex-auto overflow-y-auto p-6 flex flex-col gap-4">{children}</div>

      {/* Footer */}
      {footer && (
        <>
          <MessageRoom />
          <div className="border-t border-m3-outline-variant p-4">{footer}</div>
        </>
      )}
    </ModalContainer>
  );
}
