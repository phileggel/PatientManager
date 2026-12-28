import { useEffect, useEffectEvent } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { getAutomaticBackup, onAutomaticBackupUpdated } from "../gateway";
import { formatBackupFailure } from "../shared/errorPresenter";

const TAG = "[useAutomaticBackupNotice]";

/**
 * DBB-026, DBB-030 — says at the opening that the automatic backup failed, or that no folder
 * was ever chosen, and later that the backup of a new day failed. The application mounts it once.
 */
export function useAutomaticBackupNotice(openBackup: () => void) {
  const { t } = useTranslation("db-backup");

  const tell = useEffectEvent(async (isOpening: boolean, signal: AbortSignal) => {
    const result = await getAutomaticBackup();
    if (!result.success || signal.aborted) return;
    const { is_on, folder, failure } = result.data;
    if (is_on && failure) {
      const reason = t(formatBackupFailure(failure.reason).reasonKey);
      toastService.showSilently("error", t("automatic.notice.failed", { reason }), {
        label: t("automatic.notice.open"),
        onClick: openBackup,
      });
    } else if (isOpening && folder === null) {
      toastService.show("warning", t("automatic.notice.not_set"), {
        label: t("automatic.notice.choose"),
        onClick: openBackup,
      });
    }
  });

  useEffect(() => {
    const mounted = new AbortController();
    const say = (isOpening: boolean) =>
      tell(isOpening, mounted.signal).catch((error) => logger.error(TAG, "unread", { error }));
    void say(true);
    const stop = onAutomaticBackupUpdated(() => void say(false));
    return () => {
      mounted.abort();
      stop();
    };
  }, []);
}
