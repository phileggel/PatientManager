import { $, browser } from "@wdio/globals";
import { waitUntilGone } from "./navigation";
import { setReactInputValue, setReactSelectValue } from "./seed";

/** Types the name in the patient's field, which has the focus, and takes the first choice. */
export async function choosePatientByKeyboard(name: string): Promise<void> {
  // Real key presses: the list opens on them, its first choice taken by Enter.
  await browser.keys([...name]);
  await $("#procedure-form-patient-create").waitForDisplayed({ timeout: 5000 });
  await browser.keys(["Enter"]);
  // The field shows the name as soon as it is typed: only the list, closed, says it is chosen.
  await waitUntilGone(() => $("#procedure-form-patient-create"), 5000, "the list of patients");
}

/** Opens a procedure from the "…" menu of its row. */
export async function openProcedureFromList(id: string): Promise<void> {
  const more = await $(`#procedure-more-${id}`);
  await more.waitForClickable({ timeout: 10000 });
  await more.click();
  const edit = await $(`#procedure-more-${id}-edit`);
  await edit.waitForClickable({ timeout: 5000 });
  await edit.click();
}

/** Opens the procedures page on a month, the list kept to what the search finds. */
export async function openProceduresOf(year: string, month: string, search: string) {
  await browser.keys(["Escape"]); // closes what an earlier suite left open
  const nav = await $("#nav-procedures");
  await nav.waitForClickable({ timeout: 10000 });
  await nav.click();
  await $("#procedure-search").waitForDisplayed({ timeout: 5000 });
  await setReactSelectValue("year-selector", year);
  await setReactSelectValue("month-selector", month);
  await setReactInputValue("procedure-search", search);
}

/** The page keeps its month for the session: the next suites get the default one back. */
export async function forgetProceduresMonth() {
  await browser.execute(() => {
    sessionStorage.removeItem("procedureSelectedMonth");
    sessionStorage.removeItem("procedureSelectedYear");
  });
}
