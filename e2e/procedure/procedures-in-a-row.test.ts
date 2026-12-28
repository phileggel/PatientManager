import assert from "node:assert";
import { $, $$, browser } from "@wdio/globals";
import { focusedId, waitUntilGone } from "../helpers/navigation";
import { choosePatientByKeyboard } from "../helpers/procedure-form";
import {
  readPatientIdByName,
  readProcedureTypeIdByName,
  seedPatient,
  seedProcedure,
  seedProcedureType,
  setReactInputValue,
  setReactSelectValue,
} from "../helpers/seed";

// PRC-S7 — only a real browser sends a form on Enter, and gives the keys to what holds the focus.
describe("a procedure is added without the mouse", () => {
  const run = "E2E Suite 1241";
  const type = `Acte ${run}`;
  const patient = `Rose ${run}`;

  before(async () => {
    await seedProcedureType(type, "10,00");
    await seedPatient(patient);
    await seedProcedure(
      await readPatientIdByName(patient),
      await readProcedureTypeIdByName(type),
      "2025-05-07",
    );
    await browser.keys(["Escape"]);
    const nav = await $("#nav-procedures");
    await nav.waitForClickable({ timeout: 10000 });
    await nav.click();
    await $("#procedure-search").waitForDisplayed({ timeout: 5000 });
    await setReactSelectValue("year-selector", "2025");
    await setReactSelectValue("month-selector", "5");
    await setReactInputValue("procedure-search", run);
  });

  after(async () => {
    await browser.keys(["Escape"]);
    await browser.execute(() => {
      sessionStorage.removeItem("procedureSelectedMonth");
      sessionStorage.removeItem("procedureSelectedYear");
    });
  });

  it("prc_s7 Ctrl+N, the name, Enter to choose, Enter to add, then the next one", async () => {
    await browser.keys(["Control", "n"]);
    await $("#procedure-form-modal").waitForDisplayed({ timeout: 5000 });
    assert.strictEqual(await focusedId(), "procedure-form-patient");
    // A set value leaves the focus where it is; the next procedure keeps this date (PRC-022).
    await setReactInputValue("procedure-form-date", "08/05/2025");
    await choosePatientByKeyboard(patient);

    await browser.keys(["Enter"]);

    const added = $("#procedure-form-added");
    await added.waitForDisplayed({ timeout: 8000 });
    assert.ok((await added.getText()).includes(patient));
    assert.strictEqual(await focusedId(), "procedure-form-patient");
    assert.strictEqual(await $("#procedure-form-patient").getValue(), "");
    assert.strictEqual(
      await $("#procedure-form-type").getValue(),
      await readProcedureTypeIdByName(type),
    );

    // The next one, sent from the list of types.
    await choosePatientByKeyboard(patient);
    await browser.execute(() => document.getElementById("procedure-form-type")?.focus());
    await browser.keys(["Enter"]);
    // It is the patient's second one on that day (PRO-S13).
    await $("#procedure-form-second-dialog").waitForDisplayed({ timeout: 8000 });
    assert.strictEqual(await focusedId(), "procedure-form-second-back");
    await $("#procedure-form-second-confirm").click();
    await browser.waitUntil(async () => (await $("#procedure-form-patient").getValue()) === "", {
      timeout: 8000,
      timeoutMsg: "the second procedure is not added",
    });

    await browser.keys(["Escape"]);
    await waitUntilGone(() => $("#procedure-form-modal"), 8000, "the window that adds");
    await browser.waitUntil(async () => (await $$('[id^="procedure-edit-"]').length) === 3, {
      timeout: 8000,
      timeoutMsg: "the two procedures are not in the list",
    });
  });
});
