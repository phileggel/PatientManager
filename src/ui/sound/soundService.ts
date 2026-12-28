import { logger } from "@/infra/logger";
import { areSoundsOn } from "@/infra/settings/store";
// In the script itself: a webview does not always play a file served by the application, and
// the content policy lets nothing fetch one.
import refusedFile from "./refused.wav?inline";
import savedFile from "./saved.wav?inline";

const TAG = "[soundService]";

/** `saved` says that what the user asked for is done; `refused`, that it was refused or failed. */
type Sound = "saved" | "refused";

const FILES: Record<Sound, string> = { saved: savedFile, refused: refusedFile };

const read = new Map<Sound, AudioBuffer>();
let output: AudioContext | undefined;
let playing: AudioBufferSourceNode | undefined;
let lastAsked = 0;

async function start(sound: Sound) {
  const asked = ++lastAsked;
  try {
    output ??= new AudioContext();
    let samples = read.get(sound);
    if (!samples) {
      const base64 = FILES[sound].slice(FILES[sound].indexOf(",") + 1);
      const bytes = Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
      samples = await output.decodeAudioData(bytes.buffer);
      read.set(sound, samples);
    }
    await output.resume();
    if (asked !== lastAsked) return;
    playing?.stop();
    playing = output.createBufferSource();
    playing.buffer = samples;
    playing.connect(output.destination);
    playing.start();
  } catch (error) {
    // A computer without sound works as any other: the message says all.
    logger.debug(TAG, "not played", { error });
  }
}

/** The sounds of the application, one at a time: a new one stops the one being played (SND-014). */
export const soundService = {
  /** Plays a sound, unless the user turned them off (SND-020). */
  play(sound: Sound) {
    if (areSoundsOn()) void start(sound);
  },

  /** Plays a sound the user asks to hear, whatever is saved (SND-021). */
  listen(sound: Sound) {
    void start(sound);
  },
};
