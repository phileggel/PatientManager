import { CircleCheck } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { SavedDiagnosticReport } from "./useDiagnosticReport";

interface SavedReportProps {
  idPrefix: string;
  report: SavedDiagnosticReport;
}

/** DGR-014 — the saved file's name and the support code to quote. */
export function SavedReport({ idPrefix, report }: SavedReportProps) {
  const { t } = useTranslation("diagnostic-report");
  return (
    <output
      id={`${idPrefix}-saved`}
      className="flex items-start gap-3 rounded-xl bg-m3-surface-container-high p-4"
    >
      <CircleCheck size={20} className="mt-0.5 shrink-0 text-m3-primary" />
      <div className="flex flex-col gap-1 text-sm">
        <span className="text-m3-on-surface">
          {t("saved.file")} <span className="font-mono">{report.fileName}</span>
        </span>
        <span className="text-m3-on-surface-variant">
          {t("saved.send")}{" "}
          <span
            id={`${idPrefix}-code`}
            className="font-mono font-semibold text-m3-on-surface whitespace-nowrap"
          >
            {report.supportCode}
          </span>
        </span>
      </div>
    </output>
  );
}
