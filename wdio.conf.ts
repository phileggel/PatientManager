// wdio.conf.ts
// Following the official tauri-apps/webdriver-example v2 pattern.
//
// Prerequisites (one-time setup):
//   npm install --save-dev @wdio/cli @wdio/local-runner @wdio/mocha-framework \
//               @wdio/spec-reporter webdriverio @wdio/globals
//   cargo install tauri-driver
//   sudo apt-get install -y webkitgtk-webdriver   # Linux: provides WebKitWebDriver (webkit2gtk-driver before Ubuntu 26.04)
//   Windows: the msedgedriver matching the WebView2 runtime, on PATH or named
//   in TAURI_NATIVE_DRIVER (the shared CI puts it on PATH).
//
// Run:
//   npm run test:e2e          # local (headed window); Windows CI (release gate)
//   npm run test:e2e:ci       # headless (xvfb virtual display); CI runs `just ci-e2e`

import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { Options } from "@wdio/types";
import { type ChildProcess, spawn, spawnSync } from "child_process";
import os from "os";
import { fileURLToPath } from "url";

const __dirname = fileURLToPath(new URL(".", import.meta.url));

// Binary name from [[bin]] in src-tauri/Cargo.toml where path = "src/main.rs".
// Must use `tauri build --debug --no-bundle`, NOT plain `cargo build`:
// plain cargo build produces a binary that connects to the Vite dev server (devUrl).
// Only the Tauri CLI build embeds the frontend dist into the binary.
const IS_WINDOWS = process.platform === "win32";
const EXE = IS_WINDOWS ? ".exe" : "";
const BINARY_NAME = `patient_manager_app${EXE}`;
// Anchor on `__dirname` (this file's location) rather than the Node process
// cwd so the path stays correct if `npm run test:e2e` is invoked from a
// non-default cwd (e.g. a CI step with `working-directory: src-tauri`).
const BINARY_PATH = resolve(__dirname, "src-tauri", "target", "debug", BINARY_NAME);

// Ephemeral database used exclusively by the E2E test suite.
// The binary reads PATIENT_MANAGER_E2E_DB and, when set, uses that path instead
// of the normal app-data-dir location, which guarantees a clean state each run.
// The E2E build's own identifier (`tauri.e2e.conf.json`, E13) keeps its data and
// log folders apart from the real application's.
const E2E_DB_PATH = resolve(os.tmpdir(), "patient_manager_e2e.db");

/** What the backend's dialogs of a folder and of an export answer with (E12), one a session. */
let backupFolder: string | undefined;

/** The database of a session, what the automatic backup keeps beside it, and its folder. */
function removeSessionFiles(): void {
  rmSync(E2E_DB_PATH, { force: true });
  rmSync(`${E2E_DB_PATH}.automatic_backup.json`, { force: true });
  if (backupFolder) rmSync(backupFolder, { recursive: true, force: true });
  backupFolder = undefined;
}

// What a failed test or hook leaves, so that a CI run is read without running it again.
// The directory is git-ignored; CI keeps it as an artifact on failure (`just
// ci-e2e` copies it to e2e-output/ for the shared E2E job, on Linux and Windows).
const FAILURE_DIR = resolve(__dirname, "screenshots/e2e-failures");

/**
 * Write what the window shows when a test or a hook fails: the page's state (its
 * address, whether it finished loading), its source and a screenshot. Each is written on
 * its own: a window that answers one question may not answer the next (#863).
 */
async function captureFailure(suite: string, title: string): Promise<void> {
  const sanitize = (s: string) => s.replace(/[^a-zA-Z0-9-_]+/g, "_").slice(0, 80);
  const ts = new Date().toISOString().replace(/[:.]/g, "-");
  const base = resolve(FAILURE_DIR, `${sanitize(suite)}-${sanitize(title)}-${ts}`);
  // @ts-expect-error browser is injected by @wdio/globals into the runner scope
  const page = browser;
  const captures: [string, () => Promise<unknown>][] = [
    [
      "state",
      async () => {
        const state = await page.execute(() => ({
          url: location.href,
          readyState: document.readyState,
          rootChildren: document.getElementById("root")?.childElementCount ?? null,
          tauri: "__TAURI_INTERNALS__" in window,
        }));
        const windows = await page.getWindowHandles();
        writeFileSync(`${base}.json`, JSON.stringify({ ...state, windows }, null, 2));
      },
    ],
    ["page source", async () => writeFileSync(`${base}.html`, await page.getPageSource())],
    ["screenshot", () => page.saveScreenshot(`${base}.png`)],
  ];
  if (!existsSync(FAILURE_DIR)) mkdirSync(FAILURE_DIR, { recursive: true });
  for (const [what, capture] of captures) {
    try {
      await capture();
    } catch (err) {
      // oxlint-disable-next-line no-console
      console.error(`[captureFailure] ${what} not captured:`, err);
    }
  }
}

let tauriDriver: ChildProcess;
let exit = false;

export const config: Options.Testrunner = {
  // tauri-driver port — use 4446/4447 to avoid collision with other projects on the default 4444/4445.
  host: "127.0.0.1",
  port: 4446,

  // Suppress WebDriver protocol logs (COMMAND/POST/RESULT chatter) — keep warnings and errors only.
  logLevel: "warn",

  framework: "mocha",
  specs: ["./e2e/**/*.test.ts"],
  // E2E_BAIL=1 stops the run at the first failing file (the Windows E2E job).
  bail: process.env.E2E_BAIL === "1" ? 1 : 0,
  maxInstances: 1,
  capabilities: [
    {
      maxInstances: 1,
      // Prevent WebdriverIO v9 from injecting webSocketUrl:true (BiDi) —
      // WebKitWebDriver on Linux does not support BiDi and rejects the session.
      "wdio:enforceWebDriverClassic": true,
      // @ts-expect-error tauri-specific capability not in @wdio/types
      "tauri:options": { application: BINARY_PATH },
    },
  ],
  reporters: ["spec"],
  mochaOpts: { timeout: 60000 },

  afterTest: async (test, _context, result) => {
    if (!result.passed) await captureFailure(test.parent ?? "unknown-suite", test.title);
  },

  // `afterTest` does not run when a hook fails, and a start that fails is one (#863).
  afterHook: async (test, _context, result, hookName) => {
    if (!result.passed) await captureFailure(test.parent ?? "unknown-suite", hookName);
  },

  // Build the binary once before any session starts.
  // --no-bundle: skip installer packaging, just produce the binary.
  // --debug: debug profile (faster compile, includes debug symbols).
  onPrepare: () => {
    // `--config tauri.e2e.conf.json` overrides `beforeBuildCommand` so
    // the frontend builds with `vite --mode e2e` instead of the default
    // `mode='production'`. That keeps the `e2eOverride` branch (gated
    // by the dev/test/e2e mode allowlist) alive in the binary WebDriver
    // drives. See `docs/e2e-rules.md` E12.
    // The overlay also makes the Windows webview open its debugging port:
    // the webview library sets its own browser arguments, so the runtime drops
    // the ones msedgedriver passes by environment, and every session fails with
    // `session not created: DevToolsActivePort file doesn't exist`. That message
    // is the same when the driver and runtime versions differ, but the version
    // is the wrong first suspect: start the app by hand with
    // WEBVIEW2_USER_DATA_FOLDER set and read the msedgewebview2.exe command line.
    const tauriConfPath = resolve(__dirname, "src-tauri", "tauri.e2e.conf.json");
    if (!existsSync(tauriConfPath)) {
      throw new Error(
        `tauri.e2e.conf.json not found at ${tauriConfPath}. ` +
          `The E2E build needs this overlay to keep the e2eOverride branch alive — see docs/e2e-rules.md E12.`,
      );
    }
    const result = spawnSync(
      "npx",
      ["tauri", "build", "--debug", "--no-bundle", "--config", "tauri.e2e.conf.json"],
      {
        cwd: resolve(__dirname, "src-tauri"),
        stdio: "inherit",
        shell: true,
      },
    );
    if (result.status !== 0) {
      throw new Error(`tauri build failed with exit code ${result.status}`);
    }
  },

  // Start tauri-driver just before the WebDriver session is created.
  // beforeSession (not onPrepare) is correct: tauri-driver is a per-session
  // intermediary and must be alive when the worker creates the session.
  beforeSession: () => {
    // Delete any leftover ephemeral DB from a previous interrupted run.
    removeSessionFiles();
    backupFolder = mkdtempSync(join(os.tmpdir(), "patient-manager-backups-"));
    process.env.PATIENT_MANAGER_E2E_BACKUP_FOLDER = backupFolder;
    // Expose the ephemeral DB path to the binary via env var. tauri-driver
    // inherits this process environment and passes it to the launched binary.
    process.env.PATIENT_MANAGER_E2E_DB = E2E_DB_PATH;
    // The steps of the start are logged at `info`: without them, the log of a window that
    // stays blank is empty (#863).
    process.env.RUST_LOG = "info";

    // tauri-driver is expected at ~/.cargo/bin/tauri-driver (installed via `cargo install tauri-driver`).
    // In CI, ensure Rust toolchain installs to the default cargo home or adjust this path.
    // Linux finds WebKitWebDriver on PATH. Windows needs the msedgedriver that
    // matches the WebView2 runtime: named in TAURI_NATIVE_DRIVER, else on PATH.
    const nativeDriver = process.env.TAURI_NATIVE_DRIVER
      ? ["--native-driver", process.env.TAURI_NATIVE_DRIVER]
      : [];
    tauriDriver = spawn(
      resolve(os.homedir(), ".cargo", "bin", `tauri-driver${EXE}`),
      ["--port", "4446", "--native-port", "4447", ...nativeDriver],
      { stdio: [null, process.stdout, process.stderr] },
    );
    tauriDriver.on("error", (error) => {
      // oxlint-disable-next-line no-console
      console.error("tauri-driver error:", error);
      process.exit(1);
    });
    tauriDriver.on("exit", (code) => {
      if (!exit) {
        // oxlint-disable-next-line no-console
        console.error("tauri-driver exited unexpectedly with code:", code);
        process.exit(1);
      }
    });
  },

  // Kill tauri-driver cleanly after the session ends and remove the ephemeral DB.
  afterSession: () => {
    exit = true;
    tauriDriver?.kill();
    removeSessionFiles();
  },
};

// Ensure tauri-driver is killed even on unexpected process exit (Ctrl+C, SIGTERM, etc.)
function onShutdown(fn: () => void) {
  const cleanup = () => {
    try {
      fn();
    } finally {
      process.exit();
    }
  };
  process.on("exit", cleanup);
  process.on("SIGINT", cleanup);
  process.on("SIGTERM", cleanup);
  process.on("SIGHUP", cleanup);
}

onShutdown(() => {
  exit = true;
  tauriDriver?.kill();
  removeSessionFiles();
});
