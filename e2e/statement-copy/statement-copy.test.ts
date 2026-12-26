/**
 * E2E — anonymised copy of a fund payment statement (ASC-S1, ASC-032).
 *
 * Maintenance entry → database backup dialog → « Choisir un relevé » → the window shows the
 * copy → « Enregistrer la copie » → the file on disk holds the copy, and no real name. The
 * native dialogs are bypassed with E12's overrides; the statement is the invented one of the
 * fund-PDF fixtures.
 */

import { $, browser } from "@wdio/globals";
import assert from "node:assert";
import { copyFileSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { clearE2eOverrides, setE2eOverrides } from "../helpers/e2e";
import { waitUntilGone, waitUntilStill } from "../helpers/navigation";

const FIXTURE = fileURLToPath(
  new URL(
    "../../src-tauri/tests/fixtures/fund_pdf/unparsed_line_present.pdf",
    import.meta.url,
  ),
);

/** The patient of the fixture, invented: what the copy replaces. */
const REAL = ["ALICE", "MARTIN", "1234567890123"];

describe("Anonymised copy of a statement", () => {
  let workDir: string;
  let copyPath: string;

  before(async () => {
    // Under the home folder, where the backend accepts a file.
    workDir = mkdtempSync(join(os.homedir(), ".patient-manager-e2e-"));
    copyPath = join(workDir, "copy.txt");
    const statementPath = join(workDir, "statement.pdf");
    copyFileSync(FIXTURE, statementPath);
    await $("#nav-db-backup").waitForExist({ timeout: 10000 });
    await setE2eOverrides({
      pickStatementToCopyPath: statementPath,
      pickStatementCopyPath: copyPath,
    });
  });

  after(async () => {
    await clearE2eOverrides();
    // maxInstances: 1 — never leak an open modal into the next spec.
    await browser.keys("Escape");
    rmSync(workDir, { recursive: true, force: true });
  });

  it("ASC-S1 — shows the copy, then saves it with no real name", async () => {
    await browser.keys("Escape");
    await $("#nav-db-backup").click();
    await $("#statement-copy-choose").waitForEnabled({ timeout: 8000 });
    await $("#statement-copy-choose").click();

    const shown = await $("#statement-copy-text");
    await shown.waitForExist({ timeout: 15000 });
    const text = await shown.getText();
    assert.ok(text.includes("SF 28/04/2025 25,00 €"), "the act, the date and the amount are kept");
    for (const real of REAL) assert.ok(!text.includes(real), "no real value is shown");

    await $("#statement-copy-save").click();
    const saved = await $("#statement-copy-saved");
    await saved.waitForExist({ timeout: 15000 });
    assert.ok((await saved.getText()).includes("copy.txt"), "the window names the saved file");

    const file = readFileSync(copyPath, "utf8");
    for (const line of text.split("\n")) {
      assert.ok(file.includes(line.trim()), "the file holds the copy that was shown");
    }
    for (const real of REAL) assert.ok(!file.includes(real), "no real value is saved");
    // Once the copy is saved, the window narrows for 0.2 s and its button moves with it (#1143).
    await waitUntilStill("the statement copy dialog");
    await $("#statement-copy-close").click();
    await waitUntilGone(() => $("#statement-copy-dialog"), 8000, "the statement copy dialog");
  });
});
