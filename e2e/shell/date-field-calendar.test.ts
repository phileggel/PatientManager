import assert from "node:assert";
import { $, browser } from "@wdio/globals";
import { setReactInputValue } from "../helpers/seed";

// #1155 — a window makes the rest of the page inert: a calendar drawn outside it let every
// click through, to the control behind. Only a real browser shows it.
describe("the calendar of a date field in a window (#1155)", () => {
  before(async () => {
    await browser.keys(["Escape"]);
    const nav = await $("#nav-procedures");
    await nav.waitForClickable({ timeout: 10000 });
    await nav.click();
    const fab = await $("#fab-create-procedure");
    await fab.waitForClickable({ timeout: 10000 });
    await fab.click();
    await $("#procedure-form-modal").waitForDisplayed({ timeout: 5000 });
  });

  after(async () => {
    await browser.keys(["Escape"]);
  });

  it("an arrow changes the month and a click on a day sets the date", async () => {
    const field = $("#procedure-form-date");
    await setReactInputValue("procedure-form-date", "15/03/2024");
    await field.click();
    const day = $("#procedure-form-date-day-15");
    await day.waitForDisplayed({ timeout: 5000 });

    await $("#procedure-form-date-previous-month").click();
    await day.click();

    assert.strictEqual(await field.getValue(), "15/02/2024");
  });

  // #1240 — the browser closes a window on Escape by itself: only a real one shows it.
  it("Escape closes the calendar, and leaves the window open", async () => {
    await $("#procedure-form-date").click();
    const day = $("#procedure-form-date-day-15");
    await day.waitForDisplayed({ timeout: 5000 });

    await browser.keys(["Escape"]);

    await day.waitForExist({ timeout: 5000, reverse: true });
    assert.ok(await $("#procedure-form-modal").isDisplayed(), "the window is still open");
  });
});
