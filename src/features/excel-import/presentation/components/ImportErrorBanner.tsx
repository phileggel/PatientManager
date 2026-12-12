import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components/button";

interface ImportErrorBannerProps {
  message: string;
  onRetry: () => void;
  onDismiss: () => void;
}

/** What the import page shows when the file could not be read. */
export function ImportErrorBanner({ message, onRetry, onDismiss }: ImportErrorBannerProps) {
  const { t } = useTranslation("excel-import");

  return (
    <div
      className="p-4 bg-m3-error-container rounded-xl text-m3-on-error-container"
      role="alert"
      aria-live="polite"
    >
      <p className="font-medium">{t("status.import_failed")}</p>
      <p className="text-sm mt-1 opacity-90">{message}</p>
      <div className="flex gap-2 mt-3">
        <Button id="excel-import-error-retry" onClick={onRetry}>
          {t("status.retry")}
        </Button>
        <Button id="excel-import-error-dismiss" variant="secondary" onClick={onDismiss}>
          {t("action.dismiss", { ns: "common" })}
        </Button>
      </div>
    </div>
  );
}
