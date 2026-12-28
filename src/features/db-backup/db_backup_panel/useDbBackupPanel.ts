import { relaunch } from "@tauri-apps/plugin-process";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { DbBackupError } from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types/api";
import { toastService } from "@/ui/components/snackbar";
import { exportDatabase, importDatabase, pickExportFile, pickRestoreFile } from "../gateway";
import { formatDbBackupError } from "../shared/errorPresenter";

const TAG = "[useDbBackupPanel]";

interface UseDbBackupPanelReturn {
  isExporting: boolean;
  isImporting: boolean;
  isRelaunching: boolean;
  confirmOpen: boolean;
  handleExport: () => Promise<void>;
  handleImportRequest: () => Promise<void>;
  handleImportConfirm: () => Promise<void>;
  handleImportCancel: () => void;
}

/**
 * Hook for the database backup panel.
 * Manages export (R2, R3) and import (R4, R5, R6) flows. The backend opens the dialogs and
 * keeps what is picked (ADR-012).
 */
export function useDbBackupPanel(): UseDbBackupPanelReturn {
  const { t } = useTranslation("db-backup");
  const [isExporting, setIsExporting] = useState(false);
  const [isImporting, setIsImporting] = useState(false);
  const [isRelaunching, setIsRelaunching] = useState(false);
  const [confirmOpen, setConfirmOpen] = useState(false);

  /** What an action gives; null once its refusal or its failure is told. */
  const answerOf = async <T>(
    name: "pickExportFile" | "export" | "pickRestoreFile" | "import",
    action: () => Promise<ServiceResult<T, DbBackupError>>,
  ): Promise<{ data: T } | null> => {
    try {
      const result = await action();
      if (result.success) return { data: result.data };
      toastService.show("error", t(formatDbBackupError(result.error).key));
    } catch (error) {
      logger.error(TAG, name, "failed", { error });
      toastService.show("error", t("errors.unexpected"));
    }
    return null;
  };

  // ── Export (R2, R3) ────────────────────────────────────────────────────────

  const handleExport = async () => {
    const texts = { title: t("export.dialog_title"), file_kind: t("dialog_filter") };
    const picked = await answerOf("pickExportFile", () => pickExportFile(texts));
    if (!picked?.data) return; // refused, or the user gave up

    setIsExporting(true);
    const exported = await answerOf("export", exportDatabase);
    setIsExporting(false);
    if (exported) toastService.show("success", t("export.success"));
  };

  // ── Import (R4, R5, R6) ────────────────────────────────────────────────────

  /** Step 1: pick the backup, then ask (R4, R5). */
  const handleImportRequest = async () => {
    const texts = { title: t("import.dialog_title"), file_kind: t("dialog_filter") };
    const picked = await answerOf("pickRestoreFile", () => pickRestoreFile(texts));
    if (picked?.data) setConfirmOpen(true);
  };

  /** Step 2: user confirmed — run the import and relaunch (R6). */
  const handleImportConfirm = async () => {
    setConfirmOpen(false);
    setIsImporting(true);
    const imported = await answerOf("import", importDatabase);
    setIsImporting(false); // W3: always reset, even on success path before relaunch
    if (!imported) return;

    toastService.show("success", t("import.success"));
    setIsRelaunching(true);
    // Relaunch after brief delay so user sees the toast (R6)
    setTimeout(() => {
      relaunch().catch((e) => logger.error(TAG, "relaunch failed", { error: e }));
    }, 1500);
  };

  const handleImportCancel = () => setConfirmOpen(false);

  return {
    isExporting,
    isImporting,
    isRelaunching,
    confirmOpen,
    handleExport,
    handleImportRequest,
    handleImportConfirm,
    handleImportCancel,
  };
}
