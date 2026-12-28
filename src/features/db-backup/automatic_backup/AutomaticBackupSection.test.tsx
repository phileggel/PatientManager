import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AutomaticBackupState } from "@/bindings";

vi.mock("../gateway", () => ({
  getAutomaticBackup: vi.fn(),
  chooseAutomaticBackupFolder: vi.fn(),
  setAutomaticBackup: vi.fn(),
  retryAutomaticBackup: vi.fn(),
  onAutomaticBackupUpdated: vi.fn(() => () => {}),
}));

import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import * as gateway from "../gateway";
import { AutomaticBackupSection } from "./AutomaticBackupSection";

const NEVER: AutomaticBackupState = {
  is_on: false,
  folder: null,
  last_made_at: null,
  failure: null,
};
const ON: AutomaticBackupState = {
  is_on: true,
  folder: "/media/disk/Backups",
  last_made_at: "2026-12-28T09:02:00",
  failure: null,
};
const FAILED: AutomaticBackupState = {
  ...ON,
  failure: { reason: "FolderMissing", at: "2026-12-29T08:00:00" },
};
const given = <T,>(data: T) => ({ success: true, data }) as const;

async function shown(state: AutomaticBackupState) {
  vi.mocked(gateway.getAutomaticBackup).mockResolvedValue(given(state));
  await act(async () => render(<AutomaticBackupSection disabled={false} />));
}

const toggle = () => screen.getByRole("switch");
const press = (name: RegExp) => userEvent.click(screen.getByRole("button", { name }));

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(toastService, "show").mockImplementation(() => {});
});

describe("AutomaticBackupSection", () => {
  it.each([
    ["the button", () => press(/choose a folder/i)],
    ["the switch", () => userEvent.click(toggle())],
  ])("dbb_024 off with no folder: %s asks for one and turns it on", async (_, act) => {
    vi.mocked(gateway.chooseAutomaticBackupFolder).mockResolvedValue(given(ON));
    await shown(NEVER);
    expect(toggle()).not.toBeChecked();

    await act();

    expect(gateway.setAutomaticBackup).not.toHaveBeenCalled();
    expect(toggle()).toBeChecked();
    expect(screen.getByText("/media/disk/Backups")).toBeInTheDocument();
    expect(document.getElementById("db-backup-automatic-last")).toHaveTextContent(
      "28/12/2026 at 09:02",
    );
  });

  it("changes nothing when the user gives up the dialog", async () => {
    vi.mocked(gateway.chooseAutomaticBackupFolder).mockResolvedValue(given(null));
    await shown(NEVER);
    await press(/choose a folder/i);
    expect(toggle()).not.toBeChecked();
    expect(toastService.show).not.toHaveBeenCalled();
  });

  it("dbb_029 turned off, a former failure is said no more", async () => {
    vi.mocked(gateway.setAutomaticBackup).mockResolvedValue(given({ ...FAILED, is_on: false }));
    await shown(FAILED);

    await userEvent.click(toggle());

    expect(gateway.setAutomaticBackup).toHaveBeenCalledWith(false);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("dbb_031 turned on again, the folder remembered is used", async () => {
    vi.mocked(gateway.setAutomaticBackup).mockResolvedValue(given(ON));
    await shown({ ...ON, is_on: false });

    await userEvent.click(toggle());

    expect(gateway.setAutomaticBackup).toHaveBeenCalledWith(true);
    expect(gateway.chooseAutomaticBackupFolder).not.toHaveBeenCalled();
  });

  it.each([
    ["FolderMissing", /29\/12\/2026.*folder cannot be found/],
    ["NotWritable", /cannot be written/],
    ["DiskFull", /disk is full/],
    ["Failed", /copy could not be made/],
  ] as const)("dbb_025 a failure says its reason: %s", async (reason, text) => {
    await shown({ ...FAILED, failure: { reason, at: "2026-12-29T08:00:00" } });
    expect(screen.getByRole("alert")).toHaveTextContent(text);
  });

  it("dbb_s8 tried again once the disk is plugged in", async () => {
    vi.mocked(gateway.retryAutomaticBackup).mockResolvedValue(given(ON));
    await shown(FAILED);

    await press(/try again/i);

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /try again/i })).not.toBeInTheDocument();
  });

  it("snd_011 a backup tried again that fails once more has the refusal's sound", async () => {
    vi.mocked(gateway.retryAutomaticBackup).mockResolvedValue(given(FAILED));
    await shown(FAILED);
    expect(soundService.play).not.toHaveBeenCalled();

    await press(/try again/i);

    expect(vi.mocked(soundService.play).mock.calls).toEqual([["refused"]]);
  });

  it("dbb_015 a folder of the application is refused", async () => {
    vi.mocked(gateway.chooseAutomaticBackupFolder).mockResolvedValue({
      success: false,
      error: { code: "InsideAppFolder" },
    });
    await shown(NEVER);
    await press(/choose a folder/i);
    expect(toastService.show).toHaveBeenCalledWith(
      "error",
      expect.stringContaining("belongs to the application"),
    );
  });

  it("says so when the call itself fails, and can be used again", async () => {
    vi.mocked(gateway.retryAutomaticBackup).mockRejectedValue(new Error("ipc dropped"));
    await shown(FAILED);
    await press(/try again/i);
    expect(toastService.show).toHaveBeenCalledWith("error", expect.stringContaining("unexpected"));
    expect(screen.getByRole("button", { name: /try again/i })).toBeEnabled();
  });

  it("follows the backup of a new day", async () => {
    await shown(FAILED);
    vi.mocked(gateway.getAutomaticBackup).mockResolvedValue(given(ON));
    await act(async () => vi.mocked(gateway.onAutomaticBackupUpdated).mock.calls[0]?.[0]());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says that it is read, then that it could not be", async () => {
    let fail = (_: Error) => {};
    vi.mocked(gateway.getAutomaticBackup).mockReturnValue(
      new Promise((_, reject) => {
        fail = reject;
      }),
    );
    render(<AutomaticBackupSection disabled={false} />);
    expect(document.getElementById("db-backup-automatic-pending")).toBeInTheDocument();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();

    await act(async () => fail(new Error("ipc dropped")));

    expect(document.getElementById("db-backup-automatic-pending")).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent("Error loading data");
  });

  it("dbb_029 turned off as the window closes, a former failure is said no more", async () => {
    let answer = (_: ReturnType<typeof given<AutomaticBackupState>>) => {};
    vi.mocked(gateway.setAutomaticBackup).mockReturnValue(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    vi.mocked(gateway.getAutomaticBackup).mockResolvedValue(given(FAILED));
    const { unmount } = await act(async () => render(<AutomaticBackupSection disabled={false} />));
    await userEvent.click(toggle());
    unmount();

    await act(async () => answer(given({ ...FAILED, is_on: false })));

    expect(toastService.show).not.toHaveBeenCalled();
  });

  it("dbb_026 a failure is told once the window is closed", async () => {
    let answer = (_: ReturnType<typeof given<AutomaticBackupState>>) => {};
    vi.mocked(gateway.retryAutomaticBackup).mockReturnValue(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    vi.mocked(gateway.getAutomaticBackup).mockResolvedValue(given(FAILED));
    const { unmount } = await act(async () => render(<AutomaticBackupSection disabled={false} />));
    await press(/try again/i);
    expect(document.getElementById("db-backup-automatic-pending")).toBeInTheDocument();
    unmount();

    await act(async () => answer(given(FAILED)));

    expect(toastService.show).toHaveBeenCalledWith(
      "error",
      expect.stringContaining("folder cannot be found"),
    );
  });
});
