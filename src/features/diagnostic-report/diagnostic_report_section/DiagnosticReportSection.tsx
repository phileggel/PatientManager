import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components";
import { toastService } from "@/ui/components/snackbar";
import { SavedReport } from "../shared/SavedReport";
import { useDiagnosticReport } from "../shared/useDiagnosticReport";

interface DiagnosticReportSectionProps {
  /** The dialog is busy with an export or a restore. */
  disabled: boolean;
}

/**
 * DGR-010 to DGR-014 — the « Rapport de diagnostic » section of the database
 * backup dialog: one button, then the saved file's name and its support code.
 */
export function DiagnosticReportSection({ disabled }: DiagnosticReportSectionProps) {
  const { t } = useTranslation("diagnostic-report");
  const { isGenerating, saved, generate } = useDiagnosticReport((key) =>
    toastService.show("error", t(key)),
  );

  return (
    <div className="flex flex-col gap-3">
      <div>
        <h3 className="text-base font-medium text-m3-on-surface">{t("section.title")}</h3>
        <p className="mt-1 text-sm text-m3-on-surface-variant leading-relaxed">
          {t("section.description")}
        </p>
      </div>
      {saved && <SavedReport idPrefix="diagnostic-report" report={saved} />}
      <div className="flex justify-end">
        <Button
          id="diagnostic-report-generate"
          variant="secondary"
          onClick={generate}
          loading={isGenerating}
          disabled={disabled || isGenerating}
        >
          {t("section.button")}
        </Button>
      </div>
    </div>
  );
}
