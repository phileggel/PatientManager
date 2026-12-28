import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-process", () => ({
  relaunch: vi.fn(),
}));

vi.mock("../gateway", () => ({
  pickExportFile: vi.fn(),
  pickRestoreFile: vi.fn(),
  exportDatabase: vi.fn(),
  importDatabase: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

import * as process from "@tauri-apps/plugin-process";
import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import { useDbBackupPanel } from "./useDbBackupPanel";

const DONE = { success: true, data: null } as const;
const picked = (data: boolean) => ({ success: true, data }) as const;
const refused = (code: "InsideAppFolder" | "ExportFailed" | "BackupCorrupted") =>
  ({ success: false, error: { code } }) as const;

beforeEach(() => {
  vi.clearAllMocks();
});

describe("useDbBackupPanel — export flow (R2, R3)", () => {
  async function exported() {
    const { result } = renderHook(() => useDbBackupPanel());
    await act(() => result.current.handleExport());
    return result;
  }

  it("exports nothing when the user gives up the dialog", async () => {
    vi.mocked(gateway.pickExportFile).mockResolvedValue(picked(false));

    await exported();

    expect(gateway.exportDatabase).not.toHaveBeenCalled();
    expect(toastService.show).not.toHaveBeenCalled();
  });

  it("dbb_015 a place of the application's own is refused before the export", async () => {
    vi.mocked(gateway.pickExportFile).mockResolvedValue(refused("InsideAppFolder"));

    await exported();

    expect(gateway.exportDatabase).not.toHaveBeenCalled();
    expect(toastService.show).toHaveBeenCalledWith("error", "db-backup:errors.inside_app_folder");
  });

  it("exports to the file picked, and says so", async () => {
    vi.mocked(gateway.pickExportFile).mockResolvedValue(picked(true));
    vi.mocked(gateway.exportDatabase).mockResolvedValue(DONE);

    await exported();

    expect(gateway.pickExportFile).toHaveBeenCalledWith({
      title: "export.dialog_title",
      file_kind: "dialog_filter",
    });
    expect(toastService.show).toHaveBeenCalledWith("success", "export.success");
  });

  it("maps a typed export error to its presenter key and resets isExporting (F27)", async () => {
    vi.mocked(gateway.pickExportFile).mockResolvedValue(picked(true));
    vi.mocked(gateway.exportDatabase).mockResolvedValue(refused("ExportFailed"));

    const result = await exported();

    expect(toastService.show).toHaveBeenCalledWith("error", "db-backup:errors.export_failed");
    expect(result.current.isExporting).toBe(false);
  });

  it("falls back to the generic key when the export gateway throws (IPC safety net)", async () => {
    vi.mocked(gateway.pickExportFile).mockResolvedValue(picked(true));
    vi.mocked(gateway.exportDatabase).mockRejectedValue(new Error("ipc dropped"));

    const result = await exported();

    expect(toastService.show).toHaveBeenCalledWith("error", "errors.unexpected");
    expect(result.current.isExporting).toBe(false);
  });
});

describe("useDbBackupPanel — import flow (R4, R5, R6)", () => {
  async function requested(isPicked: boolean) {
    vi.mocked(gateway.pickRestoreFile).mockResolvedValue(picked(isPicked));
    const { result } = renderHook(() => useDbBackupPanel());
    await act(() => result.current.handleImportRequest());
    return result;
  }

  it("asks nothing when the user gives up the dialog", async () => {
    const result = await requested(false);
    expect(result.current.confirmOpen).toBe(false);
  });

  it("asks once a backup is picked, and restores nothing on cancel", async () => {
    const result = await requested(true);
    expect(result.current.confirmOpen).toBe(true);

    act(() => result.current.handleImportCancel());

    expect(result.current.confirmOpen).toBe(false);
    expect(gateway.importDatabase).not.toHaveBeenCalled();
  });

  it("restores and starts again on confirm", async () => {
    vi.mocked(gateway.importDatabase).mockResolvedValue(DONE);
    vi.mocked(process.relaunch).mockResolvedValue(undefined);
    vi.useFakeTimers();

    const result = await requested(true);
    await act(() => result.current.handleImportConfirm());
    expect(toastService.show).toHaveBeenCalledWith("success", "import.success");

    await act(() => vi.runAllTimersAsync());
    expect(process.relaunch).toHaveBeenCalled();
    vi.useRealTimers();
  });

  it("maps a typed import error to its presenter key and resets isImporting (F27)", async () => {
    vi.mocked(gateway.importDatabase).mockResolvedValue(refused("BackupCorrupted"));

    const result = await requested(true);
    await act(() => result.current.handleImportConfirm());

    expect(toastService.show).toHaveBeenCalledWith("error", "db-backup:errors.backup_corrupted");
    expect(result.current.isImporting).toBe(false);
    expect(process.relaunch).not.toHaveBeenCalled(); // DBB-S1
  });

  it("falls back to the generic key when the import gateway throws (IPC safety net)", async () => {
    vi.mocked(gateway.importDatabase).mockRejectedValue(new Error("ipc dropped"));

    const result = await requested(true);
    await act(() => result.current.handleImportConfirm());

    expect(toastService.show).toHaveBeenCalledWith("error", "errors.unexpected");
    expect(result.current.isImporting).toBe(false);
  });
});
