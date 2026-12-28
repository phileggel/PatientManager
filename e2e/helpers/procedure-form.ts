import { $, browser } from "@wdio/globals";
import { waitUntilGone } from "./navigation";

/** Types the name in the patient's field, which has the focus, and takes the first choice. */
export async function choosePatientByKeyboard(name: string): Promise<void> {
  // Real key presses: the list opens on them, its first choice taken by Enter.
  await browser.keys([...name]);
  await $("#procedure-form-patient-create").waitForDisplayed({ timeout: 5000 });
  await browser.keys(["Enter"]);
  // The field shows the name as soon as it is typed: only the list, closed, says it is chosen.
  await waitUntilGone(() => $("#procedure-form-patient-create"), 5000, "the list of patients");
}
