import { $, browser } from "@wdio/globals";
import { openManagementPage } from "../helpers/navigation";
import { captureScreen } from "../helpers/screens";
import { seedBankAccount, seedFund, seedPatient, seedProcedureType } from "../helpers/seed";

/** The pages of the management window: its entry, what shows the page is ready. */
const PAGES: [string, string, string][] = [
  ["patients", "#mgmt-card-patients", "#patient-search"],
  ["funds", "#mgmt-card-funds", "#fund-search"],
  ["procedure-types", "#mgmt-card-procedure-types", "#procedure-type-search"],
  ["fund-payments", "#mgmt-card-fund-payment", "#add-fund-payment-form"],
  ["direct-payments", "#mgmt-card-direct-payments", "#direct-payment-awaited"],
  ["fund-wires", "#mgmt-card-fund-wires", "#fund-wire-list"],
  ["bank-accounts", "#mgmt-card-bank-accounts", "#bank-account-search"],
];

/** The windows the side rail opens: its entry, the window. */
const WINDOWS: [string, string, string][] = [
  ["import-window", "#nav-import", "#import-modal"],
  ["management-window", "#nav-management", "#management-modal"],
  ["settings-window", "#nav-settings", "#settings-modal"],
  ["backup-window", "#nav-db-backup", "#db-backup-modal"],
];

// #842 — CI compares these captures with main's: the database is this file's own, empty but
// for the rows seeded here, and no page shown depends on today's date.
describe("the key screens are captured (#842)", () => {
  before(async () => {
    await seedPatient("Claire Exemple");
    await seedFund("931", "Caisse Exemple");
    await seedProcedureType("Séance", "50");
    await seedBankAccount("Compte Exemple");
  });

  beforeEach(async () => {
    await browser.keys(["Escape"]);
  });

  for (const [name, card, ready] of PAGES) {
    it(`the ${name} page`, async () => {
      await openManagementPage(card, ready);
      await captureScreen(name);
    });
  }

  for (const [name, entry, dialog] of WINDOWS) {
    it(`the ${name}`, async () => {
      await $("#nav-dashboard").click();
      await $(entry).click();
      await $(dialog).waitForDisplayed({ timeout: 8000 });
      await captureScreen(name);
    });
  }
});
