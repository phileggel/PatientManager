import assert from "node:assert";
import { $, browser } from "@wdio/globals";
import { waitUntilGone, waitUntilStill } from "../helpers/navigation";
import { forgetProceduresMonth, openProceduresOf } from "../helpers/procedure-form";
import {
  readPatientIdByName,
  readProcedureTypeIdByName,
  seedPatient,
  seedProcedure,
  seedProcedureType,
} from "../helpers/seed";

// #1290 — what only the real window shows: columns held in place, and the focus on a row.
describe("the list of procedures", () => {
  const run = "E2E Liste 1290";
  let id = "";

  before(async () => {
    await seedProcedureType(`Acte ${run}`, "10,00");
    await seedPatient(`Alice ${run}`);
    id = await seedProcedure(
      await readPatientIdByName(`Alice ${run}`),
      await readProcedureTypeIdByName(`Acte ${run}`),
      "2025-06-10",
    );
    await openProceduresOf("2025", "6", run);
    await $(`#procedure-row-${id}`).waitForDisplayed({ timeout: 10000 });
  });

  after(forgetProceduresMonth);

  it("keeps the actions and the patient in view when it scrolls sideways", async () => {
    const places = await browser.execute((rowId: string) => {
      const cells = [...document.querySelectorAll(`#${CSS.escape(rowId)} td`)];
      const box = cells[0].closest("table")?.parentElement as HTMLElement;
      const width = box.style.maxWidth;
      const lefts = () => cells.slice(0, 3).map((cell) => cell.getBoundingClientRect().left);
      box.style.maxWidth = "500px"; // narrower than the columns, whatever the window
      const before = lefts();
      box.scrollLeft = 120;
      const after = lefts();
      box.scrollLeft = 0;
      box.style.maxWidth = width;
      return { before, after };
    }, `procedure-row-${id}`);

    assert.deepStrictEqual(places.after.slice(0, 2), places.before.slice(0, 2));
    assert.ok(places.after[2] < places.before[2], "the other columns do not scroll");
  });

  it("PRC-014: Enter on a row opens its procedure", async () => {
    await browser.execute(
      (rowId: string) => document.getElementById(rowId)?.focus(),
      `procedure-row-${id}`,
    );
    await browser.keys(["Enter"]);
    await $("#procedure-form-amount").waitForDisplayed({ timeout: 5000 });
    // The same key, taken by the window too, would save and close it.
    await waitUntilStill("the procedure window");
    assert.ok(await $("#procedure-form-modal").isExisting(), "the window closed at once");
    await browser.keys(["Escape"]);
    await waitUntilGone(() => $("#procedure-form-modal"), 8000, "the procedure window");
  });
});
