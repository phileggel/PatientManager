import assert from "node:assert";
import { $, $$, browser } from "@wdio/globals";
import { formArea } from "../helpers/layout";
import { openManagementPage } from "../helpers/navigation";

// #738 — under WebKit a form window gave its scrolling area no height: 40 px of
// padding for a few hundred of content. Chromium (the visual proofs) never showed it.
describe("form windows show their fields (#738)", () => {
  it("the procedure window's form is as tall as its content", async () => {
    await browser.keys(["Escape"]);
    const nav = await $("#nav-procedures");
    await nav.waitForClickable({ timeout: 10000 });
    await nav.click();
    const fab = await $("#fab-create-procedure");
    await fab.waitForClickable({ timeout: 10000 });
    await fab.click();
    await $("#procedure-form-modal").waitForDisplayed({ timeout: 5000 });

    const area = await formArea("procedure-form");

    assert.ok(area.content > 100, `the form has content (${area.content} px)`);
    assert.strictEqual(area.shown, area.content, "the whole form shows in an 800 px window");
    await browser.keys(["Escape"]);
  });

  it("a bank entry window's form is as tall as its content", async () => {
    await browser.keys(["Escape"]);
    await openManagementPage("#mgmt-card-direct-payments", "#direct-payment-list");
    const fab = await $("#fab-create-direct-payment");
    await fab.waitForClickable({ timeout: 5000 });
    await fab.click();
    await $("#direct-payment-add-modal").waitForDisplayed({ timeout: 5000 });

    const area = await formArea("direct-payment-add-form");

    assert.ok(area.content > 100, `the form has content (${area.content} px)`);
    assert.strictEqual(area.shown, area.content, "the whole form shows");
    await browser.keys(["Escape"]);
  });
});

// #1239 — the browser's own choice at the opening is the header's cross: only the real window
// makes it, and the field takes the focus back.
describe("form windows open ready to be filled (#1239)", () => {
  const focused = () => browser.execute(() => document.activeElement?.id ?? "");

  it("the procedure window opens in the patient field, and Enter leaves it open", async () => {
    await browser.keys(["Escape"]);
    const nav = await $("#nav-procedures");
    await nav.waitForClickable({ timeout: 10000 });
    await nav.click();
    const fab = await $("#fab-create-procedure");
    await fab.waitForClickable({ timeout: 10000 });
    await fab.click();
    await $("#procedure-form-modal").waitForDisplayed({ timeout: 5000 });
    assert.strictEqual(await focused(), "procedure-form-patient");

    await browser.keys(["Enter"]);

    // Sent as it is, the form is refused: its messages say that Enter was taken into account.
    await browser.waitUntil(async () => (await $$('#procedure-form [role="alert"]').length) > 0, {
      timeout: 5000,
      timeoutMsg: "Enter did not send the form",
    });
    assert.ok(await $("#procedure-form-modal").isDisplayed(), "the window is still open");
    await browser.keys(["Escape"]);
  });

  it("a bank entry window opens in its date, the calendar closed", async () => {
    await browser.keys(["Escape"]);
    await openManagementPage("#mgmt-card-direct-payments", "#direct-payment-list");
    const fab = await $("#fab-create-direct-payment");
    await fab.waitForClickable({ timeout: 5000 });
    await fab.click();
    await $("#direct-payment-add-modal").waitForDisplayed({ timeout: 5000 });

    assert.strictEqual(await focused(), "direct-payment-add-date");
    assert.ok(!(await $("#direct-payment-add-date-day-1").isExisting()), "no calendar");
    await browser.keys(["Escape"]);
  });
});
