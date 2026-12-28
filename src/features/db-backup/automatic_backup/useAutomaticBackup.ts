import { useEffect, useEffectEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AutomaticBackupState, DbBackupError } from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types/api";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import {
  chooseAutomaticBackupFolder,
  getAutomaticBackup,
  onAutomaticBackupUpdated,
  retryAutomaticBackup,
  setAutomaticBackup,
} from "../gateway";
import { formatBackupFailure, formatDbBackupError } from "../shared/errorPresenter";

const TAG = "[useAutomaticBackup]";

type Answer = ServiceResult<AutomaticBackupState | null, DbBackupError>;

/** The automatic backup as the window shows it, and what the user does with it. */
export function useAutomaticBackup() {
  const { t } = useTranslation("db-backup");
  const [state, setState] = useState<AutomaticBackupState | null>(null);
  const [isUnread, setIsUnread] = useState(false);
  const [isBusy, setIsBusy] = useState(false);
  const isShown = useRef(true);

  const read = useEffectEvent(async (signal: AbortSignal) => {
    const result = await getAutomaticBackup().catch((error) => {
      logger.error(TAG, "unread", { error });
      return null;
    });
    if (signal.aborted) return;
    setIsUnread(!result?.success);
    if (result?.success) setState(result.data);
  });

  useEffect(() => {
    const shown = new AbortController();
    isShown.current = true;
    void read(shown.signal);
    const stop = onAutomaticBackupUpdated(() => void read(shown.signal));
    return () => {
      shown.abort();
      isShown.current = false;
      stop();
    };
  }, []);

  /** DBB-026 — a backup that failed is said in the window, or by a message once it is closed. */
  const show = (answer: AutomaticBackupState) => {
    setState(answer);
    if (!answer.is_on || !answer.failure) return;
    if (isShown.current) {
      soundService.play("refused");
      return;
    }
    const reason = t(formatBackupFailure(answer.failure.reason).reasonKey);
    toastService.show("error", t("automatic.notice.failed", { reason }));
  };

  /** Shows what an action answers; none, the user gave up. */
  const run = async (action: () => Promise<Answer>) => {
    setIsBusy(true);
    try {
      const result = await action();
      if (!result.success) toastService.show("error", t(formatDbBackupError(result.error).key));
      else if (result.data) show(result.data);
    } catch (error) {
      logger.error(TAG, "action failed", { error });
      toastService.show("error", t("errors.unexpected"));
    } finally {
      setIsBusy(false);
    }
  };

  const chooseFolder = () => run(() => chooseAutomaticBackupFolder(t("automatic.dialog_title")));

  return {
    state,
    isUnread,
    isBusy,
    chooseFolder,
    // DBB-021 — with no folder yet, turning it on is choosing one.
    turn: (isOn: boolean) =>
      isOn && !state?.folder ? chooseFolder() : run(() => setAutomaticBackup(isOn)),
    retry: () => run(retryAutomaticBackup),
  };
}
