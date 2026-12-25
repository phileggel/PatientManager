import { useTranslation } from "react-i18next";
import type { ImportExecutionResult, RefusedSheetReason } from "@/bindings";

interface ImportResultBannerProps {
  result: ImportExecutionResult;
}

/** EXI-210 — why the month of a selected sheet was left as it was. */
const REFUSAL_KEYS: Record<RefusedSheetReason, string> = {
  MonthBlocked: "result.refused_month_blocked",
  NoAcceptedRow: "result.refused_no_accepted_row",
};

/** A file with no monthly sheet refuses none: its patients and funds were imported. */
function titleKey({ months_imported, refused_sheets }: ImportExecutionResult): string {
  if (refused_sheets.length === 0) return "result.title";
  return months_imported > 0 ? "result.title_partial" : "result.title_none";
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
export function ImportResultBanner({ result }: ImportResultBannerProps) {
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
      <p className="font-medium text-m3-on-tertiary-container">{t(titleKey(result))}</p>
      <div className="mt-4 grid grid-cols-4 gap-4">
        <div>
          <p className="text-sm text-m3-on-surface-variant">{t("result.months_imported")}</p>
          <p className="text-2xl font-bold text-m3-primary">{result.months_imported}</p>
          {result.refused_sheets.map(({ sheet, reason }) => (
            <p key={sheet} className="text-xs text-m3-on-surface">
              {t(REFUSAL_KEYS[reason], { month: t(`sheet_selection.sheets.${sheet}`) })}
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
