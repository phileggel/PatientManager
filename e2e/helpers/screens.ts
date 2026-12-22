/**
 * The key screens a run leaves in `e2e-output/screens/`: CI's `screens` job compares each
 * with main's (#842). A capture shows invented, fixed data only: a value that changes from
 * one run to the next would read as a difference.
 */
import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { browser } from "@wdio/globals";

const SCREENS_DIR = fileURLToPath(new URL("../../e2e-output/screens/", import.meta.url));

/** Saves what the window shows as `<name>.png`, once nothing moves and no field blinks. */
export async function captureScreen(name: string): Promise<void> {
  await browser.execute(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await browser.waitUntil(
    async () =>
      browser.execute(
        () =>
          document.fonts.status === "loaded" &&
          document.getAnimations().every((animation) => animation.playState !== "running"),
      ),
    { timeout: 8000, timeoutMsg: `${name}: the window was still moving after 8000 ms` },
  );
  mkdirSync(SCREENS_DIR, { recursive: true });
  await browser.saveScreenshot(`${SCREENS_DIR}${name}.png`);
}
