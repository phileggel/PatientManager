import { useTranslation } from "react-i18next";
import { Button, Dialog } from "@/ui/components";
import { SavedReport } from "../shared/SavedReport";
import { useReportProblemDialog, useReportProblemWindow } from "./useReportProblemDialog";

/** #349 — the window that reports a problem, opened by the action of any error message. */
export function ReportProblemDialog() {
  const { isOpen, close } = useReportProblemDialog();

  // Mounted once open: each opening starts from the first state.
  return isOpen ? <ReportProblemWindow onClose={close} /> : null;
}

function ReportProblemWindow({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation("diagnostic-report");
  const { errorKey, isGenerating, saved, save } = useReportProblemWindow();

  return (
    <Dialog
      id="report-problem-dialog"
      isOpen
      onClose={onClose}
      title={t("window.title")}
      maxWidth="max-w-lg"
      disableClose={isGenerating}
      actions={
        saved ? (
          <Button id="report-problem-close" variant="primary" onClick={onClose}>
            {t("window.close")}
          </Button>
        ) : (
          <>
            <Button
              id="report-problem-cancel"
              variant="secondary"
              onClick={onClose}
              disabled={isGenerating}
            >
              {t("window.cancel")}
            </Button>
            <Button
              id="report-problem-save"
              variant="primary"
              onClick={save}
              loading={isGenerating}
              disabled={isGenerating}
            >
              {t("window.save")}
            </Button>
          </>
        )
      }
    >
      {saved ? (
        <SavedReport idPrefix="report-problem" report={saved} />
      ) : (
        <div className="flex flex-col gap-4 text-sm leading-relaxed">
          <p>{t("window.intro")}</p>
          <ReportList
            title={t("window.holds.title")}
            items={[t("window.holds.version"), t("window.holds.database"), t("window.holds.log")]}
          />
          <ReportList
            title={t("window.leaves_out.title")}
            items={[t("window.leaves_out.data"), t("window.leaves_out.document")]}
          />
          {errorKey && (
            // No report action here: the window is the report's own.
            <p id="report-problem-error" role="alert" className="text-m3-error">
              {t(errorKey)}
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}

function ReportList({ title, items }: { title: string; items: string[] }) {
  return (
    <div>
      <h4 className="font-medium text-m3-on-surface">{title}</h4>
      <ul className="mt-1 list-disc pl-5">
        {items.map((item) => (
          <li key={item}>{item}</li>
        ))}
      </ul>
    </div>
  );
}
