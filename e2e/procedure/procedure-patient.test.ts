import assert from "node:assert";
import { $, browser } from "@wdio/globals";
import { waitUntilGone } from "../helpers/navigation";
import {
  forgetProceduresMonth,
  openProcedureFromList,
  openProceduresOf,
} from "../helpers/procedure-form";
import {
  readPatientIdByName,
  readProcedureTypeIdByName,
  seedPatient,
  seedProcedure,
  seedProcedureType,
  setReactInputValue,
} from "../helpers/seed";

// PRC-S11 — two windows, one over the other, and the event that brings the patient saved back.
describe("a patient corrected from the window of a procedure", () => {
  const run = "E2E Patient 1279";
  const ssn = "0000000012790";
  let id = "";

  before(async () => {
    await seedProcedureType(`Acte ${run}`, "10,00");
    await seedPatient(`Lea ${run}`);
    id = await seedProcedure(
      await readPatientIdByName(`Lea ${run}`),
      await readProcedureTypeIdByName(`Acte ${run}`),
      "2025-07-10",
    );
    await openProceduresOf("2025", "7", run);
  });

  after(forgetProceduresMonth);

  it("PRC-S11: shows the SSN added, and keeps the amount typed, both recorded", async () => {
    await openProcedureFromList(id);
    const amount = $("#procedure-form-amount");
    await amount.waitForDisplayed({ timeout: 5000 });
    await setReactInputValue("procedure-form-amount", "52,50");

    await $("#procedure-form-edit-patient").click();
    await $("#edit-patient-ssn").waitForDisplayed({ timeout: 5000 });
    await setReactInputValue("edit-patient-ssn", ssn);
    await $("#edit-patient-submit").click();
    await waitUntilGone(() => $("#edit-patient-modal"), 8000, "the patient's window");

    const patient = $("#procedure-form-update-patient");
    await browser.waitUntil(async () => (await patient.getValue()).includes(ssn), {
      timeout: 8000,
      timeoutMsg: "the procedure's window does not show the SSN added",
    });
    assert.strictEqual(await amount.getValue(), "52,50");
    await $("#procedure-form-modal-update").click();
    await waitUntilGone(() => $("#procedure-form-modal"), 8000, "the procedure window");

    await openProcedureFromList(id);
    await amount.waitForDisplayed({ timeout: 5000 });
    assert.strictEqual(await amount.getValue(), "52,50");
    assert.ok((await patient.getValue()).includes(ssn), "the SSN is not recorded");
    await browser.keys(["Escape"]);
    await waitUntilGone(() => $("#procedure-form-modal"), 8000, "the procedure window");
  });
});
