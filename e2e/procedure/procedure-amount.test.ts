import assert from "node:assert";
import { $, browser } from "@wdio/globals";
import { waitUntilGone } from "../helpers/navigation";
import {
  readPatientIdByName,
  readProcedureTypeIdByName,
  seedPatient,
  seedProcedure,
  seedProcedureType,
  setReactInputValue,
  setReactSelectValue,
} from "../helpers/seed";

// NUM-S1 to its last step: the amount goes through the window, the command and the
// total computed in Rust. The amounts are typed in an edit, as only the test of an
// addition drives the patient's ComboboxField (E14); an add and an edit share the field and its refusal.
describe("an amount typed with a third decimal", () => {
  // The search on this suffix leaves these two procedures alone in the totals.
  const run = "E2E Centime 1048";
  const ids: string[] = [];

  before(async () => {
    const type = `Acte ${run}`;
    await seedProcedureType(type, "10,00");
    const typeId = await readProcedureTypeIdByName(type);
    for (const name of [`Claire ${run}`, `Emma ${run}`]) {
      await seedPatient(name);
      ids.push(await seedProcedure(await readPatientIdByName(name), typeId, "2025-03-04"));
    }
  });

  after(async () => {
    // The page keeps its month for the session: the next suites get the default one back.
    await browser.execute(() => {
      sessionStorage.removeItem("procedureSelectedMonth");
      sessionStorage.removeItem("procedureSelectedYear");
    });
  });

  it("num_s1: the month's total grows by twice what the field shows", async () => {
    await browser.keys(["Escape"]); // closes what an earlier suite left open
    const nav = await $("#nav-procedures");
    await nav.waitForClickable({ timeout: 10000 });
    await nav.click();
    await $("#procedure-search").waitForDisplayed({ timeout: 5000 });
    await setReactSelectValue("year-selector", "2025");
    await setReactSelectValue("month-selector", "3");
    await setReactInputValue("procedure-search", run);

    for (const id of ids) {
      const edit = await $(`#procedure-edit-${id}`);
      await edit.waitForClickable({ timeout: 10000 });
      await edit.click();
      await $("#procedure-form-amount").waitForDisplayed({ timeout: 5000 });
      const amount = await $("#procedure-form-amount");
      await amount.click();
      await setReactInputValue("procedure-form-amount", "42,505");
      await browser.keys(["Tab"]); // leaving the field shows what will be recorded
      await browser.waitUntil(async () => (await amount.getValue()) === "42,51", {
        timeout: 5000,
        timeoutMsg: "the field does not show 42,51",
      });
      await (await $("#procedure-form-modal-update")).click();
      await waitUntilGone(() => $("#procedure-form-modal-update"), 8000, "the procedure window");
    }

    // Digits only: the mark and the place of the euro sign follow the locale.
    const total = async () =>
      (await (await $("#procedure-summary-billed")).getText()).replace(/\D/g, "");
    await browser.waitUntil(async () => (await total()) === "8502", {
      timeout: 8000,
      timeoutMsg: "the billed total is not 85.02",
    });
    assert.strictEqual(await total(), "8502");
  });
});
