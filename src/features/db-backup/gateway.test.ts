import { beforeEach, describe, expect, it, vi } from "vitest";

const commands = vi.hoisted(() => ({
  pickExportFile: vi.fn(),
  exportDatabase: vi.fn(),
  pickRestoreFile: vi.fn(),
  importDatabase: vi.fn(),
  getAutomaticBackup: vi.fn(),
  chooseAutomaticBackupFolder: vi.fn(),
  setAutomaticBackup: vi.fn(),
  retryAutomaticBackup: vi.fn(),
}));
const listen = vi.hoisted(() => vi.fn());
vi.mock("@/bindings", () => ({ commands }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));

import * as gateway from "./gateway";

const TEXTS = { title: "Choose", file_kind: "Backup" };

beforeEach(() => {
  vi.clearAllMocks();
});

describe("db-backup/gateway — typed ServiceResult pass-through", () => {
  it.each([
    ["pickExportFile", () => gateway.pickExportFile(TEXTS), [TEXTS]],
    ["exportDatabase", () => gateway.exportDatabase(), []],
    ["pickRestoreFile", () => gateway.pickRestoreFile(TEXTS), [TEXTS]],
    ["importDatabase", () => gateway.importDatabase(), []],
    ["getAutomaticBackup", () => gateway.getAutomaticBackup(), []],
    ["chooseAutomaticBackupFolder", () => gateway.chooseAutomaticBackupFolder("Pick"), ["Pick"]],
    ["setAutomaticBackup", () => gateway.setAutomaticBackup(true), [true]],
    ["retryAutomaticBackup", () => gateway.retryAutomaticBackup(), []],
  ] as const)("%s gives the answer, or the typed error", async (name, call, args) => {
    const command = commands[name];
    command.mockResolvedValueOnce({ status: "ok", data: "answer" });
    expect(await call()).toEqual({ success: true, data: "answer" });
    expect(command).toHaveBeenCalledWith(...args);

    const error = { code: "PathRejected" };
    command.mockResolvedValueOnce({ status: "error", error });
    expect(await call()).toEqual({ success: false, error });
  });
});

describe("db-backup/gateway — onAutomaticBackupUpdated", () => {
  it("listens until it is stopped", async () => {
    const unlisten = vi.fn();
    listen.mockResolvedValue(unlisten);
    const listener = vi.fn();

    const stop = gateway.onAutomaticBackupUpdated(listener);
    expect(listen).toHaveBeenCalledWith("automatic_backup_updated", listener);
    stop();

    await vi.waitFor(() => expect(unlisten).toHaveBeenCalledOnce());
  });

  it("goes on when it cannot listen", async () => {
    listen.mockRejectedValue(new Error("no event"));
    expect(() => gateway.onAutomaticBackupUpdated(vi.fn())()).not.toThrow();
  });
});
