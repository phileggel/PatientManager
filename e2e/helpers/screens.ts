/**
 * The key screens a run leaves in `e2e-output/screens/`: CI's `screens` job compares each
 * with main's (#842). A capture shows invented, fixed data only: a value that changes from
 * one run to the next would read as a difference.
 */
import { mkdirSync, writeFileSync } from "node:fs";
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
  const image = await paintedImage(name);
  mkdirSync(SCREENS_DIR, { recursive: true });
  writeFileSync(`${SCREENS_DIR}${name}.png`, image, "base64");
}

/**
 * The window once painted: the page can be ready in the DOM and the screen still show the
 * one before, half redrawn. Two frames must pass, then three captures in a row be the same.
 */
async function paintedImage(name: string): Promise<string> {
  await browser.execute(() => {
    const root = document.documentElement;
    delete root.dataset.e2ePainted;
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        root.dataset.e2ePainted = "true";
      }),
    );
  });
  await browser.waitUntil(
    async () => browser.execute(() => document.documentElement.dataset.e2ePainted === "true"),
    { timeout: 8000, timeoutMsg: `${name}: the window drew no frame in 8000 ms` },
  );
  let image = "";
  let same = 0;
  await browser.waitUntil(
    async () => {
      const next = await browser.takeScreenshot();
      same = next === image ? same + 1 : 0;
      image = next;
      return same === 2;
    },
    {
      timeout: 8000,
      interval: 150,
      timeoutMsg: `${name}: the window was still being painted after 8000 ms`,
    },
  );
  return image;
}
