import { CircleCheckBig, CircleExclamationPoint, Info, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ReportProblemLink } from "../error";
import type { SnackbarAction, SnackbarType } from "./toastService";

interface SnackbarProps {
  id: string;
  type: SnackbarType;
  message: string;
  action?: SnackbarAction;
  onDismiss: () => void;
}

/**
 * Snackbar Light Color Palette
 * Clean, simple colors for notification feedback
 */
const colorMap: Record<SnackbarType, { bgVar: string; textVar: string }> = {
  success: {
    bgVar: "--color-snackbar-success-bg",
    textVar: "--color-snackbar-success-text",
  },
  error: {
    bgVar: "--color-snackbar-error-bg",
    textVar: "--color-snackbar-error-text",
  },
  info: {
    bgVar: "--color-snackbar-info-bg",
    textVar: "--color-snackbar-info-text",
  },
  warning: {
    bgVar: "--color-snackbar-warning-bg",
    textVar: "--color-snackbar-warning-text",
  },
};

const iconMap: Record<SnackbarType, React.ReactNode> = {
  success: <CircleCheckBig size={20} />,
  error: <CircleExclamationPoint size={20} />,
  info: <Info size={20} />,
  warning: <CircleExclamationPoint size={20} />,
};

export function Snackbar({ id, type, message, action, onDismiss }: SnackbarProps) {
  const colors = colorMap[type];
  const { t } = useTranslation("common");

  return (
    <div
      style={{
        backgroundColor: `var(${colors.bgVar})`,
        color: `var(${colors.textVar})`,
      }}
      className="rounded-lg px-4 py-3 flex items-center gap-3 animate-slide-in-from-bottom"
      role="alert"
    >
      <div className="shrink-0">{iconMap[type]}</div>
      <p className="flex-1 text-sm font-medium">{message}</p>
      {type === "error" && <ReportProblemLink id={`${id}-report`} onOpened={onDismiss} />}
      {action && (
        <button
          id={`${id}-action`}
          type="button"
          className="shrink-0 cursor-pointer text-sm font-semibold underline underline-offset-2"
          onClick={() => {
            onDismiss();
            action.onClick();
          }}
        >
          {action.label}
        </button>
      )}
      <button
        id={`${id}-dismiss`}
        type="button"
        onClick={onDismiss}
        className="hover:opacity-70 p-1 shrink-0 transition-opacity"
        aria-label={t("aria.dismiss_notification")}
      >
        <X size={18} />
      </button>
    </div>
  );
}
