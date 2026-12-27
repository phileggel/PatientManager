import { $, $$, browser } from "@wdio/globals";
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

// #1238 — only the real window has the popover the message is shown in: placed in a window
// that closed at the same time, it threw, and the whole page went blank.
describe("a procedure's window closes as it shows its message", () => {
  const run = "E2E Message 1238";
  const type = `Acte ${run}`;
  const patient = `Alice ${run}`;
  let firstId = "";

  const rows = () => $$('[id^="procedure-edit-"]').length;

  before(async () => {
    await seedProcedureType(type, "10,00");
    await seedPatient(patient);
    firstId = await seedProcedure(
      await readPatientIdByName(patient),
      await readProcedureTypeIdByName(type),
      "2025-04-07",
    );
    await browser.keys(["Escape"]);
    const nav = await $("#nav-procedures");
    await nav.waitForClickable({ timeout: 10000 });
    await nav.click();
    await $("#procedure-search").waitForDisplayed({ timeout: 5000 });
    await setReactSelectValue("year-selector", "2025");
    await setReactSelectValue("month-selector", "4");
    await setReactInputValue("procedure-search", run);
    await $(`#procedure-edit-${firstId}`).waitForClickable({ timeout: 10000 });
    await browser.execute(() => {
      window.__e2eSnackbars = true;
    });
  });

  // Each test starts on the page: a window an earlier one left open closes, its message goes.
  beforeEach(async () => {
    await browser.keys(["Escape"]);
    await waitUntilGone(() => $("#procedure-form-modal"), 8000, "the procedure window");
    await waitUntilGone(() => $('[id^="snackbar-"]'), 15000, "the message before");
  });

  after(async () => {
    await browser.execute(() => {
      window.__e2eSnackbars = undefined;
      sessionStorage.removeItem("procedureSelectedMonth");
      sessionStorage.removeItem("procedureSelectedYear");
    });
  });

  it("#1238 — an added procedure is in the list, under its message", async () => {
    await $("#fab-create-procedure").click();
    const field = await $("#procedure-form-patient");
    await field.waitForDisplayed({ timeout: 5000 });
    await field.click();
    // Real key presses: the list opens on them, its first choice taken by Enter.
    await browser.keys([...patient]);
    await $("#procedure-form-patient-create").waitForDisplayed({ timeout: 5000 });
    await browser.keys(["Enter"]);
    await browser.waitUntil(async () => (await field.getValue()).includes(patient), {
      timeout: 5000,
      timeoutMsg: "the patient is not chosen",
    });
    await setReactSelectValue("procedure-form-type", await readProcedureTypeIdByName(type));
    await setReactInputValue("procedure-form-date", "08/04/2025");
    await setReactInputValue("procedure-form-amount", "38,00");
    await $("#procedure-form-modal-add").click();
    await waitUntilGone(() => $("#procedure-form-modal"), 8000, "the procedure window");

    await $('[id^="snackbar-"]').waitForDisplayed({ timeout: 5000 });
    await browser.waitUntil(async () => (await rows()) === 2, {
      timeout: 8000,
      timeoutMsg: "the added procedure is not in the list",
    });
  });

  it("#1238 — an edited procedure leaves the list there, under its message", async () => {
    await $(`#procedure-edit-${firstId}`).click();
    await $("#procedure-form-amount").waitForDisplayed({ timeout: 5000 });
    await setReactInputValue("procedure-form-amount", "52,50");
    await $("#procedure-form-modal-update").click();
    await waitUntilGone(() => $("#procedure-form-modal"), 8000, "the procedure window");

    await $('[id^="snackbar-"]').waitForDisplayed({ timeout: 5000 });
    await $(`#procedure-edit-${firstId}`).waitForDisplayed({ timeout: 5000 });
  });
});
