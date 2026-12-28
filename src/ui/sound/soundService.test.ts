import { beforeEach, describe, expect, it, vi } from "vitest";
import { logger } from "@/infra/logger";
import { setSoundsOn } from "@/infra/settings/store";

// The real service: the test setup replaces it everywhere else.
vi.unmock("@/ui/sound/soundService");
vi.unmock("@/ui/components/snackbar/toastService");

/** What a loudspeaker would have played, and what was stopped, in order. */
const heard: string[] = [];

class FakeOutput {
  destination = {};
  resume = async () => {};
  decodeAudioData = async (bytes: ArrayBuffer) => ({ size: bytes.byteLength });
  createBufferSource() {
    return {
      buffer: { size: 0 },
      connect: () => {},
      start() {
        heard.push(`start ${this.buffer.size}`);
      },
      stop() {
        heard.push(`stop ${this.buffer.size}`);
      },
    };
  }
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 5));

/** The service of an application just opened. */
async function opened() {
  vi.resetModules();
  return (await import("./soundService")).soundService;
}

/** The message shown once a procedure is added, in an application just opened. */
async function added() {
  vi.resetModules();
  const { toastService } = await import("@/ui/components/snackbar/toastService");
  const shown = vi.fn();
  toastService.subscribe(shown);
  toastService.show("success", "Procedure added successfully!");
  await settled();
  return shown;
}

beforeEach(() => {
  heard.length = 0;
  localStorage.clear();
  vi.stubGlobal("AudioContext", FakeOutput);
});

describe("soundService", () => {
  it("snd_020 plays from the first opening, one sound for each outcome", async () => {
    const sounds = await opened();
    sounds.play("saved");
    await settled();
    sounds.play("refused");
    await settled();

    const starts = heard.filter((event) => event.startsWith("start"));
    expect(new Set(starts).size).toBe(2);
  });

  it("snd_s2 turned off, the application opened again: the message, and no sound", async () => {
    setSoundsOn(false);
    expect(await added()).toHaveBeenCalledOnce();
    (await opened()).play("refused");
    await settled();
    expect(heard).toEqual([]);
  });

  it("snd_014 a new sound stops the one being played", async () => {
    const sounds = await opened();
    sounds.play("saved");
    await settled();
    const [first] = heard;
    sounds.play("refused");
    await settled();
    expect(heard[1]).toBe(first?.replace("start", "stop"));
    expect(heard).toHaveLength(3);
  });

  it("snd_014 of two sounds asked at once, the last is the one heard", async () => {
    const sounds = await opened();
    sounds.play("saved");
    sounds.play("refused");
    await settled();
    expect(heard).toHaveLength(1);
  });

  it("snd_021 lets the user hear a sound whatever is saved", async () => {
    setSoundsOn(false);
    const sounds = await opened();
    sounds.listen("saved");
    await settled();
    expect(heard).toHaveLength(1);
  });

  it("snd_s5 a computer without sound shows the message, and no error", async () => {
    const error = vi.spyOn(logger, "error");
    vi.stubGlobal("AudioContext", undefined);
    expect(await added()).toHaveBeenCalledOnce();
    expect(error).not.toHaveBeenCalled();
  });
});
