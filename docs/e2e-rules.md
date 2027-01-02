# E2E Rules

What this project adds to daneel's common rules (`rules/e2e.md` of `app@daneel`, EE-n), read first. The suite drives the Tauri window through WebDriver.

Rule numbers (E1, E2, …) are stable IDs, never reused: the code cites them. A rule that became common is listed in § Common rules, with the rule that replaces it, while something still cites its number. Numbers up to E14 are taken, whether or not the rule is still here (#1090).

**The journeys** (TE-2): each management page opened and its main actions played; a bank statement reconciled from its PDF; a fund payment report read and a line split; a fund wire entered on open procedures; the diagnostic report; the anonymised copy of a statement; the key screens, listed in `e2e/shell/screens.test.ts` and captured by `captureScreen` (#842); and what only the real window shows (a panel's size, a field out of view, a native dialog). A clause of an issue that only the real window can prove adds its own.

## E2 — A `ui/` component forwards its `id` to the DOM element

An `id` (FE-19) that stops at the wrapper component is found by no selector, and the script that checks ids does not see it.

## E6 — The helper of EE-2 is `setReactInputValue`

From `e2e/helpers/seed.ts` (`setReactSelectValue` for a select): WebdriverIO's `setValue()` does not
reliably trigger React's `onChange` in WebKitGTK. A form F30 lists as moved is then sent with its
fields empty and refused; any other form keeps its submit disabled.

## E7 — A `DateField` takes `DD/MM/YYYY`

It is a text input, and `setReactInputValue` gives it the format it displays, not ISO. Today's date is pre-filled: always override it (EE-4).

## E10 — A removal wait uses `waitUntilGone`

Its timeout is stated, as EE-5 asks: `waitUntilGone(() => $("#my-modal"), 8000, "the modal")` (`e2e/helpers/navigation.ts`); when a new element replaces it, wait for that one instead.

## E11 — The E2E build hides the snackbars

A seed's success snackbar can cover the next button a test clicks. A test that checks a
snackbar first runs `browser.execute(() => { window.__e2eSnackbars = true; })`.

## E12 — How the E2E build answers a native dialog

A test cannot drive a native dialog, so a gateway answers in its place. The backend opens the backups' own (ADR-012): with
`PATIENT_MANAGER_E2E_BACKUP_FOLDER` set (`wdio.conf.ts`), a debug build answers the folder's and the export's, never the restore's.

- A gateway method that wraps a native API and is reachable from the screen routes through `e2eOverride("<method name>", real)` (`src/lib/e2e.ts`).
- One typed key per method in `Window["__e2e"]`, named after it, never `as any`, mirrored by
  hand in `e2e/helpers/e2e.ts`. A test sets its overrides and clears them itself.
- The override lives only in the modes `e2eOverride` lists (`development`, `test`, `e2e`): an
  allowlist, never "not production". A new mode is added there by name.
- E11's switch stays a separate global: the helpers replace `window.__e2e` whole.

## E13 — An E2E run never shares the real application's folders

The E2E build MUST keep an `identifier` of its own in `src-tauri/tauri.e2e.conf.json`, so its
data and log folders never overlap the real application's: `PATIENT_MANAGER_E2E_DB` moves the database only.

## E14 — An E2E test drives a `ComboboxField` only for what the real window alone proves

Scripted events do not reach the HeadlessUI combobox (ADR-005): a test that needs a procedure seeds it with `seedProcedure` (`e2e/helpers/seed.ts`). A test of adding a procedure through its window picks the patient with real key presses (`browser.keys`): unlike scripted events, they reach the combobox. A click outside its open list is proved here too: jsdom, unlike the real window, lets a click through an inert element (#1362). The rest of the combobox is proved by tests that render the real one (TE-14, #820).

## Common rules

**E1** — FE-19 and EE-1.
**E4** — FE-19 and EE-1.
**E5** — FE-20 and EE-1.
**E9** — EE-4.
