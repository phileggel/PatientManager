/**
 * E2E — diagnostic report (DGR-010, DGR-011, DGR-014, DGR-020, DGR-021).
 *
 * Maintenance entry → database backup dialog → « Générer le rapport » → the
 * section shows the saved file and its support code, and the file on disk
 * carries that code. The native save dialog is bypassed with E12's
 * `pickDiagnosticReportPath` override; the report is written by the real
 * command, under the home directory where the backend accepts a destination.
 *
 * DGR-S1, DGR-S5 (#349): the same report asked from an error, above the window that
 * failed — only the real browser says whether the message there can be clicked.
 */

import { $, browser } from "@wdio/globals";
import assert from "node:assert";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import { join } from "node:path";
import { clearE2eOverrides, setE2eOverrides } from "../helpers/e2e";
import { clickWhenSettled, openManagementPage, waitUntilGone, waitUntilStill } from "../helpers/navigation";
import { seedFund, setReactInputValue } from "../helpers/seed";
import { tauriInvoke } from "../helpers/tauri-invoke";

// On Windows the temporary folder is inside the home folder.
const outsideHome = join(
  process.platform === "win32" ? join(os.homedir(), "..") : os.tmpdir(),
  "patient-manager-outside-home.txt",
);

describe("Diagnostic report", () => {
  let workDir: string;
  let reportPath: string;

  before(async () => {
    workDir = mkdtempSync(join(os.homedir(), ".patient-manager-e2e-"));
    reportPath = join(workDir, "diagnostic.txt");
    await $("#nav-db-backup").waitForExist({ timeout: 10000 });
    await seedFund("E2E-DGR", "E2E report fund");
    await setE2eOverrides({ pickDiagnosticReportPath: reportPath });
  });

  after(async () => {
    await clearE2eOverrides();
    await browser.execute(() => {
      window.__e2eSnackbars = undefined;
    });
    // maxInstances: 1 — never leak an open modal into the next spec.
    await browser.keys("Escape");
    rmSync(outsideHome, { force: true });
    rmSync(workDir, { recursive: true, force: true });
  });

  it("saves a report and shows its file name and support code", async () => {
    await browser.keys("Escape");
    await $("#nav-db-backup").click();
    await $("#db-backup-modal").waitForExist({ timeout: 8000 });

    const generate = await $("#diagnostic-report-generate");
    await generate.waitForEnabled({ timeout: 8000 });
    await generate.click();

    const saved = await $("#diagnostic-report-saved");
    await saved.waitForExist({ timeout: 15000 });
    assert.ok(
      (await saved.getText()).includes("diagnostic.txt"),
      "the section names the saved file",
    );
    const code = await $("#diagnostic-report-code").getText();
    assert.match(code, /^[A-HJ-NP-Z2-9]{4}-[A-HJ-NP-Z2-9]{4}$/, "the support code has two groups of four");

    const report = readFileSync(reportPath, "utf8");
    assert.ok(report.includes(`Support code: ${code}`), "the file carries the code shown");
    assert.ok(report.includes("== Row counts =="), "the file carries the database sections");
  });

  it("DGR-S1, DGR-S5: reports a failed save from its error, the window left open", async () => {
    await browser.keys("Escape");
    await openManagementPage("#mgmt-card-funds", "#fund-search");
    const funds = await tauriInvoke<{ id: string; fund_identifier: string }[]>("read_all_funds", {});
    assert.ok(funds.ok, "the funds are read");
    const fund = funds.data.find((candidate) => candidate.fund_identifier === "E2E-DGR");
    assert.ok(fund, "the seeded fund is listed");
    await browser.execute(() => {
      window.__e2eSnackbars = true;
    });

    await clickWhenSettled(`#fund-edit-${fund.id}`);
    await $("#edit-fund-modal").waitForExist({ timeout: 8000 });
    // The save fails: the fund is gone by then.
    const deleted = await tauriInvoke("delete_fund", { id: fund.id });
    assert.ok(deleted.ok, "the fund is deleted behind the window");
    await setReactInputValue("edit-fund-name", "Typed before the failure");
    await clickWhenSettled("#edit-fund-modal-submit");

    const report = await $('#edit-fund-modal [id^="snackbar-"][id$="-report"]');
    await report.waitForExist({ timeout: 8000 });
    await waitUntilStill("the error message");
    await report.click();
    await $("#report-problem-dialog").waitForExist({ timeout: 8000 });

    rmSync(outsideHome, { force: true });
    await setE2eOverrides({ pickDiagnosticReportPath: outsideHome });
    await $("#report-problem-save").click();
    const refusal = await $("#report-problem-error");
    await refusal.waitForExist({ timeout: 8000 });
    // A write that failed would show another message: only the place is refused here.
    assert.match(await refusal.getText(), /location is not allowed/);
    assert.equal(existsSync(outsideHome), false, "no file is written");

    const fromError = join(workDir, "from-error.txt");
    await setE2eOverrides({ pickDiagnosticReportPath: fromError });
    await $("#report-problem-save").click();
    await $("#report-problem-saved").waitForExist({ timeout: 15000 });
    await $("#report-problem-close").click();
    await waitUntilGone(() => $("#report-problem-dialog"), 8000, "the report window");

    const text = readFileSync(fromError, "utf8");
    assert.match(text, /ERROR frontend: .*update fund/i, "the screen's message is in the report");
    const refused = text.split("\n").filter((line) => line.includes("update_fund: no such fund"));
    assert.ok(refused.some((line) => line.includes(fund.id)), "so is the backend's, of this fund");
    assert.ok(!text.includes("Typed before the failure"), "what was typed is not");
    assert.equal(
      await $("#edit-fund-name").getValue(),
      "Typed before the failure",
      "the window is still open, with what was typed",
    );
  });
});
