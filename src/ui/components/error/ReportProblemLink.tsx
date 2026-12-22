import { useTranslation } from "react-i18next";
import { reportProblem } from "./reportProblem";

interface ReportProblemLinkProps {
  id: string;
  /** Runs once the report window is asked for. */
  onOpened?: () => void;
}

/** #349 — the `Signaler` action of an error message, in the message's own colour. */
export function ReportProblemLink({ id, onOpened }: ReportProblemLinkProps) {
  const { t } = useTranslation("common");
  return (
    <button
      id={id}
      type="button"
      onClick={() => {
        reportProblem.open();
        onOpened?.();
      }}
      className="shrink-0 cursor-pointer text-sm font-semibold underline underline-offset-2 transition-opacity hover:opacity-70"
    >
      {t("error.report")}
    </button>
  );
}
