import { useTranslation } from "react-i18next";
import { Button, ErrorNotice } from "@/ui/components";

interface ImportErrorBannerProps {
  message: string;
  onRetry: () => void;
  onDismiss: () => void;
}

/** What the import page shows when the file could not be read. */
export function ImportErrorBanner({ message, onRetry, onDismiss }: ImportErrorBannerProps) {
  const { t } = useTranslation("excel-import");

  return (
    <ErrorNotice
      id="excel-import-error"
      title={t("status.import_failed")}
      actions={
        <>
          <Button id="excel-import-error-retry" onClick={onRetry}>
            {t("status.retry")}
          </Button>
          <Button id="excel-import-error-dismiss" variant="secondary" onClick={onDismiss}>
            {t("action.dismiss", { ns: "common" })}
          </Button>
        </>
      }
    >
      {message}
    </ErrorNotice>
  );
}
