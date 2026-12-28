/**
 * E2E — the database backups (DBB-015, DBB-022, DBB-024, ADR-012).
 *
 * The dialogs are the backend's: that of a folder and that of an export are answered with the
 * folder `wdio.conf.ts` names (E12).
 */

import assert from "node:assert";
import { readdirSync } from "node:fs";
import { $, browser } from "@wdio/globals";

const inFolder = () => readdirSync(process.env.PATIENT_MANAGER_E2E_BACKUP_FOLDER ?? "");

async function waitForFile(name: RegExp) {
  await browser.waitUntil(() => inFolder().some((file) => name.test(file)), {
    timeout: 15000,
    timeoutMsg: `no file ${name} in the folder`,
  });
}

describe("Database backups", () => {
  before(async () => {
    await $("#nav-db-backup").waitForExist({ timeout: 10000 });
    await $("#nav-db-backup").click();
    await $("#db-backup-modal").waitForExist({ timeout: 8000 });
  });

  after(async () => {
    await browser.execute(() => {
      window.__e2eSnackbars = undefined;
    });
    await browser.keys("Escape");
  });

  it("dbb_024: makes an automatic backup at once in the folder chosen", async () => {
    const isOn = $("#db-backup-automatic-switch");
    await isOn.waitForEnabled({ timeout: 8000 });
    assert.strictEqual(await isOn.getAttribute("aria-checked"), "false", "off at first");

    await isOn.click();

    await waitForFile(/^PatientManager_auto_\d{8}_\d{6}\.db\.gz$/);
    await $("#db-backup-automatic-last").waitForExist({ timeout: 8000 });
    assert.match(await $("#db-backup-automatic-last").getText(), /\d{2}:\d{2}/);
  });

  it("dbb_015: exports the database to the file chosen in the backend's dialog", async () => {
    await $("#db-backup-export").waitForEnabled({ timeout: 8000 });
    await browser.execute(() => {
      window.__e2eSnackbars = true;
    });
    await $("#db-backup-export").click();

    await waitForFile(/^backup_\d{8}_\d{6}\.db\.gz$/);
    await $('[id^="snackbar-"]').waitForExist({ timeout: 8000 });
    assert.strictEqual(await $('[id^="snackbar-"][id$="-report"]').isExisting(), false, "an error");
  });
});
