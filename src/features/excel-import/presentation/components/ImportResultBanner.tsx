import { TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { ImportExecutionResult, ImportOutcome, LeftOut } from "@/bindings";
import { Button } from "@/ui/components";
import { refusalKey } from "../../shared/unreadSheetPresenter";

interface ImportResultBannerProps {
  result: ImportExecutionResult;
  onViewReport: () => void;
}

const TITLE_KEYS: Record<ImportOutcome, string> = {
  Complete: "result.title",
  Partial: "result.title_partial",
  NoMonthImported: "result.title_none",
};

interface LeftOutNoticeProps {
  leftOut: LeftOut;
  onViewReport: () => void;
}

/** How much the import left out (EXI-212), and the report that says where. */
function LeftOutNotice({ leftOut, onViewReport }: LeftOutNoticeProps) {
  const { t } = useTranslation("excel-import");
  const counts = [
    { key: "result.left_out_months", count: leftOut.months },
    { key: "result.left_out_rows", count: leftOut.lines },
    { key: "result.left_out_columns", count: leftOut.columns },
  ].filter(({ count }) => count > 0);

  return (
    <div
      id="excel-import-left-out"
      role="status"
      className="mt-3 flex items-center gap-3 rounded-xl bg-m3-warning-container p-4 text-m3-on-warning-container"
    >
      <TriangleAlert size={20} className="shrink-0" aria-hidden="true" />
      <div className="flex-1 text-sm">
        {counts.map(({ key, count }) => (
          <p key={key} className="font-medium">
            {t(key, { count })}
          </p>
        ))}
        <p>{t("result.left_out_hint")}</p>
      </div>
      <Button id="excel-import-view-report" variant="primary" onClick={onViewReport}>
        {t("result.view_report")}
      </Button>
    </div>
  );
}

interface FigureProps {
  label: string;
  value: number;
  details: string[];
}

function Figure({ label, value, details }: FigureProps) {
  return (
    <div>
      <p className="text-sm text-m3-on-surface-variant">{label}</p>
      <p className="text-2xl font-bold text-m3-primary">{value}</p>
      {details.map((detail) => (
        <p key={detail} className="text-xs text-m3-on-surface-variant">
          {detail}
        </p>
      ))}
    </div>
  );
}

/** What an import changed, and the selected months it left as they were (EXI-210). */
export function ImportResultBanner({ result, onViewReport }: ImportResultBannerProps) {
  const { t } = useTranslation("excel-import");

  const procedureDetails: string[] = [];
  if (result.procedures_deleted > 0) {
    procedureDetails.push(
      t("result.deleted_before_reimport", { count: result.procedures_deleted }),
    );
  }
  if (result.procedures_skipped > 0) {
    procedureDetails.push(t("result.skipped", { count: result.procedures_skipped }));
  }

  return (
    <div className="p-4 bg-m3-tertiary-container/20 rounded-xl">
      <p className="font-medium text-m3-on-tertiary-container">{t(TITLE_KEYS[result.outcome])}</p>
      {result.outcome !== "Complete" && (
        <LeftOutNotice leftOut={result.left_out} onViewReport={onViewReport} />
      )}
      <div className="mt-4 grid grid-cols-4 gap-4">
        <div>
          <p className="text-sm text-m3-on-surface-variant">{t("result.months_imported")}</p>
          <p className="text-2xl font-bold text-m3-primary">{result.months_imported}</p>
          {result.refused_sheets.map((refused) => (
            <p key={refused.sheet} className="text-xs text-m3-on-surface">
              {t(refusalKey(refused, result.unread_sheets), {
                month: t(`sheet_selection.sheets.${refused.sheet}`),
              })}
            </p>
          ))}
        </div>
        <Figure
          label={t("result.patients_processed")}
          value={result.patients_created + result.patients_reused}
          details={[
            t("result.created_reused", {
              created: result.patients_created,
              reused: result.patients_reused,
            }),
          ]}
        />
        <Figure
          label={t("result.funds_processed")}
          value={result.funds_created + result.funds_reused}
          details={[
            t("result.created_reused", {
              created: result.funds_created,
              reused: result.funds_reused,
            }),
          ]}
        />
        <Figure
          label={t("result.procedures_created")}
          value={result.procedures_created}
          details={procedureDetails}
        />
      </div>
    </div>
  );
}
