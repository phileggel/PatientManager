# Frontend Rules

What this project adds to daneel's common rules (`rules/frontend.md` of `app@daneel`, FE-n), read first. A rule marked `except` departs from the one it names. How a screen looks: [design-rules.md](design-rules.md).

Rule numbers (F0, F1, …) are stable IDs, never reused: the code cites them. A rule that became common keeps its number in § Common rules, with the rule that replaces it.

## Structure

**F0** — The layout is FE-1. What differs today stays until a task moves it: the shell is `src/features/shell/`; the translations are in `src/i18n/`; `src/lib/`, the old catch-all, is sorted into the buckets bit by bit, then deleted; older features keep their folders (`ARCHITECTURE.md` § Feature layout).

**F5** — What FE-5 keeps out of the frontend includes the default order of a list when it is a rule (funds are alphabetical everywhere). `just arch-check` rule A8 fails on a new logic file under `src/features/`; the ones that remain are frozen in `arch-allowlist.json` and leave it feature by feature.

## Data

**F6** — Except FE-12, until phileggel/daneel#246 states it (owner, 2026-12-12): the reference lists live in the shared cache; any other read is direct, limited to what the view shows; both follow the backend's events, except a form being filled in, which keeps the values it opened with.

**F28** — The cache is the Zustand store of `src/infra/cache/`: `sync.ts` fills it at start and refreshes it on the backend's events. No server-state library (TanStack Query, SWR): one user, one process and an in-process backend leave nothing to revalidate. A widget's own runtime state stays with it (`ui/components/snackbar/`). A hook that starts with a `commands.*` call or a `listen()` wraps it in try/catch, logging through `@/infra/logger`, so that a test without the Tauri runtime leaks no rejection.

**F20** — `listen()` races with the cleanup FE-14 asks for (React StrictMode runs an effect twice): guard it with a `cancelled` flag and, if the cleanup ran first, call at once the unlisten it resolves to.

## Elements

**F25** — An item of a navigable list (an account's row, a transaction's) takes an `id` too (FE-19): `aria-labelledby` and the E2E tests (E1–E4) rely on them.

## Errors and forms

**F27** — Except FE-11: a hook may send a refusal to the snackbar itself, its text translated from the presenter's key, instead of keeping it as state.

**F30** — A form F30 lists as moved MUST NOT judge its own fields (owner, 2026-10-18; this rule owns the list, each slice adding its forms): `ProcedureFormModal`, `CreatePatientForm`, `SplitEditor`, `AddBankTransferModal`, `EditBankTransferModal`, `AddFundPaymentPanel`, `EditFundPaymentModal`, `RecordOverpaymentModal`. Its Submit is enabled while not saving — except a bank entry window's, off while nothing is ticked (#642) — and sends the form as it is; the backend refuses every invalid field at once (`docs/error-model.md`, `{Aggregate}Invalid { reasons }`); FE-11's layers run per reason, each message in red under its field, cleared once that field is edited. An edit that changes nothing is answered unchanged by the backend. Client-side validation in a form not yet moved follows them too: typed errors with `code` fields, presenter keys, messages under the fields.

## Logging

**F15** — The logger is `@/infra/logger` (FE-24). A text passed to it is a literal (a constant tag, a message); a value goes in an object, whose texts the logger redacts except under the keys `logger.ts` allows (B44). The compiler refuses a computed text.

## Tests

**F18** — What to test: TE-2, TE-5 and `test-rules.md` § Frontend. A visual change also carries screenshots ([`visual-proof-rules.md`](visual-proof-rules.md)).

## Common rules

**F1** — FE-1.
**F2** — FE-1.
**F3** — FE-6.
**F4** — FE-1.
**F7** — FE-15.
**F9** — FE-14.
**F10** — FE-9.
**F11** — FE-19, FE-22 and `design-rules.md`.
**F12** — FE-16.
**F14** — FE-24.
**F16** — FE-17.
**F17** — FE-11 and FE-24.
**F19** — TE-15 (`rules/tests.md`).
**F22** — FE-7.
**F23** — FE-4.
**F24** — FE-17.
**F26** — FE-3.
**F29** — FE-7.
**F31** — FE-23.
**F32** — FE-20.

Retired, weak rules the common base dropped (owner, phileggel/daneel#227):

**F8** — Minimal props.
**F13** — A log at each mount.
**F21** — Comments naming the sources listened to.
