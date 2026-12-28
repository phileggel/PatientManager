import assert from "node:assert";
import { $, browser } from "@wdio/globals";
import { openManagementPage } from "../helpers/navigation";
import { seedPatient, setReactInputValue } from "../helpers/seed";
import { tauriInvoke } from "../helpers/tauri-invoke";

const PATIENT_NAME = "E2E Smoke Patient";
const RECORDED_NAME = "Hugo Marchal";

async function navigateToPatients(): Promise<void> {
  await openManagementPage("#mgmt-card-patients", "#patient-search");
}

describe("patient smoke", () => {
  beforeEach(async () => {
    await browser.keys(["Escape"]);
    await navigateToPatients();
  });

  it("patient page renders with search input", async () => {
    const searchInput = await $("#patient-search");
    assert.ok(await searchInput.isExisting(), "PatientsManager should render with search input");
  });

  it("create_patient: new patient appears in list after submit", async () => {
    await setReactInputValue("add-patient-name", PATIENT_NAME);

    const submitBtn = await $('button[type="submit"][form="add-patient-form"]');
    await submitBtn.waitForEnabled({ timeout: 5000 });
    await submitBtn.click();

    const newRow = await $("#patient-list").$(`td=${PATIENT_NAME}`);
    await newRow.waitForExist({ timeout: 10000 });
    assert.ok(await newRow.isExisting(), "Newly created patient should be visible in list");
  });

  describe("a patient recorded already", () => {
    before(async () => {
      await seedPatient(RECORDED_NAME);
    });

    it("pat_s9: a recorded patient typed again with its names swapped opens instead", async () => {
      await setReactInputValue("add-patient-name", "Marchal Hugo");
      const submitBtn = await $('button[type="submit"][form="add-patient-form"]');
      await submitBtn.waitForEnabled({ timeout: 5000 });
      await submitBtn.click();

      const view = await $('[id^="recorded-patients-use-"]');
      await view.waitForClickable({ timeout: 10000 });
      await view.click();

      const name = await $("#edit-patient-modal").$("#edit-patient-name");
      await name.waitForDisplayed({ timeout: 5000 });
      assert.equal(await name.getValue(), RECORDED_NAME);
      const patients = await tauriInvoke<{ name: string | null }[]>("read_all_patients", {});
      assert.ok(patients.ok, `read_all_patients failed: ${patients.ok ? "" : patients.error}`);
      const added = patients.data.filter((patient) => patient.name?.includes("Marchal"));
      assert.equal(added.length, 1, "no second record should be added");
    });
  });
});
