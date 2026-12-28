import type { AutomaticBackupState, DbBackupError } from "@/bindings";

/**
 * Layer 3 of the F27 typed-error pipeline for the database-backup use case.
 * Pure `code → { key }` mapping over the flat `DbBackupError` enum. The caller
 * (Layer 4) calls `t(key)`. No runtime dependency on i18next.
 *
 * Exhaustive over the union (no `default`), so a new wire variant fails to
 * compile here rather than silently dropping.
 */
export function formatDbBackupError(err: DbBackupError): { key: string } {
  switch (err.code) {
    case "InsideAppFolder":
      return { key: "db-backup:errors.inside_app_folder" };
    case "PathRejected":
      return { key: "db-backup:errors.path_rejected" };
    case "ExportFailed":
      return { key: "db-backup:errors.export_failed" };
    case "ImportFailed":
      return { key: "db-backup:errors.import_failed" };
    case "BackupCorrupted":
      return { key: "db-backup:errors.backup_corrupted" };
    case "SettingNotSaved":
      return { key: "db-backup:errors.setting_not_saved" };
  }
}

type Reason = NonNullable<AutomaticBackupState["failure"]>["reason"];

/** DBB-025 — why an automatic backup failed, and what can be done about it. */
export function formatBackupFailure(reason: Reason): { reasonKey: string; adviceKey: string } {
  const at = (name: string) => ({
    reasonKey: `db-backup:automatic.reason.${name}`,
    adviceKey: `db-backup:automatic.advice.${name}`,
  });
  switch (reason) {
    case "FolderMissing":
      return at("folder_missing");
    case "NotWritable":
      return at("not_writable");
    case "DiskFull":
      return at("disk_full");
    case "Failed":
      return at("failed");
  }
}
