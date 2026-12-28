import { LoaderCircle, TriangleExclamationPoint } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AutomaticBackupState } from "@/bindings";
import { Button, ErrorNotice, Switch } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { formatBackupFailure } from "../shared/errorPresenter";
import { useAutomaticBackup } from "./useAutomaticBackup";

/** The backup the application makes by itself (DBB-020 to DBB-031), first in the window. */
export function AutomaticBackupSection({ disabled }: { disabled: boolean }) {
  const { t } = useTranslation("db-backup");
  const { state, isUnread, isBusy, chooseFolder, turn, retry } = useAutomaticBackup();

  return (
    <div id="db-backup-automatic" className="flex flex-col gap-3">
      <div>
        <h3 className="text-base font-medium text-m3-on-surface">{t("automatic.title")}</h3>
        <p className="mt-1 text-sm text-m3-on-surface-variant leading-relaxed">
          {t("automatic.description")}
        </p>
      </div>

      {state && (
        <AutomaticBackupControls
          state={state}
          disabled={disabled || isBusy}
          chooseFolder={chooseFolder}
          turn={turn}
          retry={retry}
        />
      )}
      {isUnread && (
        <ErrorNotice id="db-backup-automatic-unread" variant="text">
          {t("common:error.loading")}
        </ErrorNotice>
      )}
      {(isBusy || (!state && !isUnread)) && (
        <p
          id="db-backup-automatic-pending"
          className="flex items-center gap-3 text-sm text-m3-on-surface-variant"
        >
          <LoaderCircle size={16} className="animate-spin text-m3-primary shrink-0" />
          {t("common:state.loading")}
        </p>
      )}
    </div>
  );
}

interface AutomaticBackupControlsProps {
  state: AutomaticBackupState;
  disabled: boolean;
  chooseFolder: () => void;
  turn: (isOn: boolean) => void;
  retry: () => void;
}

/** What the automatic backup is, and what can be done with it. */
function AutomaticBackupControls({
  state,
  disabled,
  chooseFolder,
  turn,
  retry,
}: AutomaticBackupControlsProps) {
  const { t } = useTranslation("db-backup");
  const { formatDate } = useFormatters();
  const isOn = state.is_on;
  const failure = isOn ? state.failure : null;

  return (
    <>
      {failure && (
        <div
          id="db-backup-automatic-failure"
          role="alert"
          className="flex items-start gap-3 rounded-xl bg-m3-error-container p-3 text-sm text-m3-on-error-container"
        >
          <TriangleExclamationPoint size={18} className="mt-0.5 shrink-0" aria-hidden="true" />
          <span>
            {t("automatic.failed", {
              date: formatDate(failure.at.slice(0, 10)),
              reason: t(formatBackupFailure(failure.reason).reasonKey),
              advice: t(formatBackupFailure(failure.reason).adviceKey),
            })}
          </span>
        </div>
      )}

      <Switch
        id="db-backup-automatic-switch"
        checked={isOn}
        onChange={turn}
        label={isOn ? t("automatic.on") : t("automatic.off")}
        disabled={disabled}
      />

      {isOn && <LastBackup state={state} />}

      <p className="text-xs text-m3-on-surface-variant">{t("automatic.not_encrypted")}</p>

      <div className="flex justify-end gap-2">
        {failure && (
          <Button
            id="db-backup-automatic-retry"
            variant="primary"
            onClick={retry}
            disabled={disabled}
          >
            {t("automatic.retry")}
          </Button>
        )}
        <Button
          id="db-backup-automatic-folder"
          variant={isOn ? "secondary" : "primary"}
          onClick={chooseFolder}
          disabled={disabled}
        >
          {isOn ? t("automatic.change_folder") : t("automatic.choose_folder")}
        </Button>
      </div>
    </>
  );
}

/** The day and the hour of the last one, and its folder. */
function LastBackup({ state }: { state: AutomaticBackupState }) {
  const { t } = useTranslation("db-backup");
  const { formatDate } = useFormatters();
  const made = state.last_made_at;
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 rounded-xl bg-m3-surface-container-high p-4 text-sm">
      <dt className="text-m3-on-surface-variant">{t("automatic.last")}</dt>
      <dd id="db-backup-automatic-last" className="text-m3-on-surface">
        {made
          ? t("automatic.at", { date: formatDate(made.slice(0, 10)), time: made.slice(11, 16) })
          : t("automatic.none_yet")}
      </dd>
      <dt className="text-m3-on-surface-variant">{t("automatic.folder")}</dt>
      <dd className="text-m3-on-surface break-all">{state.folder}</dd>
    </dl>
  );
}
