import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AutomaticBackupState } from "@/bindings";

vi.mock("../gateway", () => ({
  getAutomaticBackup: vi.fn(),
  onAutomaticBackupUpdated: vi.fn(() => () => {}),
}));

import { toastService } from "@/ui/components/snackbar";
import * as gateway from "../gateway";
import { useAutomaticBackupNotice } from "./useAutomaticBackupNotice";

const NEVER: AutomaticBackupState = {
  is_on: false,
  folder: null,
  last_made_at: null,
  failure: null,
};
const ON: AutomaticBackupState = { ...NEVER, is_on: true, folder: "/media/disk" };
const FAILED: AutomaticBackupState = {
  ...ON,
  failure: { reason: "FolderMissing", at: "2026-12-28T08:00:00" },
};

const openBackup = vi.fn();
const silent = () => vi.mocked(toastService.showSilently).mock.calls;
const said = () => [...vi.mocked(toastService.show).mock.calls, ...silent()];

function holds(state: AutomaticBackupState) {
  vi.mocked(gateway.getAutomaticBackup).mockResolvedValue({ success: true, data: state });
}

async function opened(state: AutomaticBackupState) {
  holds(state);
  await act(async () => renderHook(() => useAutomaticBackupNotice(openBackup)));
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe("useAutomaticBackupNotice", () => {
  it.each([
    ["dbb_026 snd_s4 the last backup failed", FAILED, "error", /folder cannot be found/],
    ["dbb_030 no folder was ever chosen", NEVER, "warning", /not backed up/],
  ] as const)("%s: said once, with a way to the window", async (_, state, type, text) => {
    await opened(state);

    expect(said()).toHaveLength(1);
    expect(said()[0]).toEqual([type, expect.stringMatching(text), expect.anything()]);
    said()[0]?.[2]?.onClick();
    expect(openBackup).toHaveBeenCalledOnce();
    // Nobody asked for the backup: its failure has no sound (SND-012).
    expect(silent()).toHaveLength(type === "error" ? 1 : 0);
  });

  it.each([
    ["a backup that works", ON],
    ["dbb_029 one turned off, a former failure included", { ...FAILED, is_on: false }],
  ])("says nothing of %s", async (_, state) => {
    await opened(state);
    expect(said()).toHaveLength(0);
  });

  it("dbb_026 a new day's backup that fails is said, no folder is not said again", async () => {
    await opened(NEVER);
    const hear = () =>
      act(async () => vi.mocked(gateway.onAutomaticBackupUpdated).mock.calls[0]?.[0]());

    await hear();
    expect(said()).toHaveLength(1);
    holds(FAILED);
    await hear();
    expect(said()[1]?.[0]).toBe("error");
  });

  it("says nothing when the state cannot be read", async () => {
    vi.mocked(gateway.getAutomaticBackup).mockRejectedValue(new Error("ipc dropped"));
    await act(async () => renderHook(() => useAutomaticBackupNotice(openBackup)));
    expect(said()).toHaveLength(0);
  });
});
