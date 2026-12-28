import { listen } from "@tauri-apps/api/event";
import { type BackupDialogTexts, commands, type DbBackupError } from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types/api";

const TAG = "[db-backup]";

type Answer<T> = { status: "ok"; data: T } | { status: "error"; error: DbBackupError };

/** The typed error on a refusal, logged, never thrown (F27). */
async function answered<T>(
  name: keyof typeof commands,
  answer: Promise<Answer<T>>,
): Promise<ServiceResult<T, DbBackupError>> {
  logger.info(TAG, name);
  const result = await answer;
  if (result.status === "error") {
    logger.error(TAG, name, "failed", { code: result.error.code });
    return { success: false, error: result.error };
  }
  return { success: true, data: result.data };
}

// The backend opens the dialogs and keeps what is picked: no path comes here (ADR-012).

/** Asks where the export goes (R2); `false` when the user gives up. */
export const pickExportFile = (texts: BackupDialogTexts) =>
  answered("pickExportFile", commands.pickExportFile(texts));

/** Exports the database to the file picked last (R7, R8). */
export const exportDatabase = () => answered("exportDatabase", commands.exportDatabase());

/** Asks which backup to restore (R4); `false` when the user gives up. */
export const pickRestoreFile = (texts: BackupDialogTexts) =>
  answered("pickRestoreFile", commands.pickRestoreFile(texts));

/**
 * Stages the backup picked last (R9, R10). The caller relaunches the application once this
 * succeeds (R6).
 */
export const importDatabase = () => answered("importDatabase", commands.importDatabase());

/** The automatic backup as it stands, once the attempt under way ends. */
export const getAutomaticBackup = () =>
  answered("getAutomaticBackup", commands.getAutomaticBackup());

/** Asks for the folder and makes a backup there (DBB-024); none when the user gives up. */
export const chooseAutomaticBackupFolder = (title: string) =>
  answered("chooseAutomaticBackupFolder", commands.chooseAutomaticBackupFolder(title));

export const setAutomaticBackup = (isOn: boolean) =>
  answered("setAutomaticBackup", commands.setAutomaticBackup(isOn));

/** Tries a failed backup again (DBB-027). */
export const retryAutomaticBackup = () =>
  answered("retryAutomaticBackup", commands.retryAutomaticBackup());

/** Hears of the backup of each new day, made or not; gives what stops it. */
export function onAutomaticBackupUpdated(listener: () => void): () => void {
  const listening = listen("automatic_backup_updated", listener);
  listening.catch((error) => logger.error(TAG, "cannot listen", { error }));
  return () => {
    listening.then((stop) => stop()).catch(() => {});
  };
}
