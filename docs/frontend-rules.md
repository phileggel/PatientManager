# Frontend Rules

What this project adds to daneel's common rules (`rules/frontend.md` of `app@daneel`, FE-n), read first. A rule marked `except` departs from the one it names. How a screen looks: [design-rules.md](design-rules.md).

Rule numbers (F0, F1, …) are stable IDs, never reused: the code cites them. A rule that became common is listed in § Common rules, with the rule that replaces it, while something still cites its number. Numbers up to F33 are taken, whether or not the rule is still here (#1090).

## Structure

**F0** — The layout is FE-1. What differs today stays until a task moves it: the shell is `src/features/shell/`; the translations are in `src/i18n/`; `src/lib/`, the old catch-all, is sorted into the buckets bit by bit, then deleted; older features keep their folders (`ARCHITECTURE.md` § Feature layout). A **modal** is a window above the main window (`ModalContainer`); a **page** is content in the main window, right of the drawer. `BankStatementPage` and `ReconciliationPage` only open a modal, despite their names.

**F5** — What FE-5 keeps out of the frontend includes the default order of a list when it is a rule (funds are alphabetical everywhere). `just arch-check` rule A8 fails on a logic file under `src/features/`, on a sum made by `reduce` or in a loop in any of its files, and on a list of backend statuses in a `.ts` one (tests and fixtures aside). Except FE-5 (owner, 2026-12-27, #1152): the screen adds up two totals of amounts being typed, and no other, each a guide that decides nothing and is saved nowhere: a split line's (`useSplitEditor.ts`, PDM-079) and a distribution's, with what it leaves to distribute (`GroupMatchCard.tsx`, PDM-036).

## Data

**F28** — The cache is the Zustand store of `src/infra/cache/`: `sync.ts` fills it at start and refreshes it on the backend's events. No server-state library (TanStack Query, SWR). A view's own read, outside the cache, uses `useBackendRead` (same folder); a form being filled in is the exception (FE-12). What the backend says of a selection being made (a total, a cover) uses `useSelectionRead`, in a form or not: it asks again when the selection changes, not on the backend's events (except FE-12). A widget's own runtime state stays with it (`ui/components/snackbar/`). A hook that starts with a `commands.*` call or a `listen()` wraps it in try/catch, logging through `@/infra/logger`, so that a test without the Tauri runtime leaks no rejection.

**F20** — `listen()` races with the cleanup FE-14 asks for (React StrictMode runs an effect twice): guard it with a `cancelled` flag and, if the cleanup ran first, call at once the unlisten it resolves to.

**F33** — A `YYYY-MM-DD` is a day, never an instant: it is read with `readIsoDay` (`ui/format/formatters.ts`), never `new Date(text)`, which is midnight UTC; two days are compared as texts.

## Elements

**F25** — An item of a navigable list (an account's row, a transaction's) takes an `id` too (FE-19): `aria-labelledby` and the E2E tests (E1, E2, E4) rely on them.

## Errors and forms

**F30** — A form F30 lists as moved MUST NOT judge its own fields (owner, 2026-10-18; this rule owns the list, each slice adding its forms): `ProcedureFormModal`, `CreatePatientForm`, `SplitEditor`, `AddBankTransferModal`, `EditBankTransferModal`, `RecordPaymentModal`, `AddFundPaymentPanel`, `EditFundPaymentModal`, `RecordOverpaymentModal`. Its Submit is enabled while not saving — except a bank entry modal's, off while nothing is ticked (#642) — and sends the form as it is; the backend refuses every invalid field at once (`docs/error-model.md`, `{Aggregate}Invalid { reasons }`); FE-11's layers run per reason, each message in red under its field, cleared once that field is edited. An edit that changes nothing is answered unchanged by the backend. Client-side validation in a form not yet moved follows them too: typed errors with `code` fields, presenter keys, messages under the fields.

## Logging

**F15** — The logger is `@/infra/logger` (FE-24). A text passed to it is a literal (a constant tag, a message); a value goes in an object, whose texts the logger redacts except under the keys `logger.ts` allows. The compiler refuses a computed text.

## Common rules

**F3** — FE-6.
**F19** — TE-15 (`rules/tests.md`).
**F24** — FE-17.
**F27** — FE-11.
