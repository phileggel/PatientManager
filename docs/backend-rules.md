# Backend Rules

What this project adds to daneel's common rules (`rules/backend.md` of `app@daneel`, BE-n), read first. A rule marked `except` departs from the one it names. For the DDD concepts, see [ddd-reference.md](ddd-reference.md).

Rule numbers (B0, B1, …) are stable IDs, never reused: the code cites them. A rule that became common keeps its number in § Common rules, with the rule that replaces it.

## Structure

**B47** — The `app` feature (BE-4), on by default, also holds the event forwarder to the window and the frontend log command. The rest links into any other adapter (the command line, an MCP server); a type an adapter and the core both use is the core's, in its module's `dto.rs`. `scripts/core-without-tauri.sh`, run by `just harness` and by CI, fails on a warning in the core-only build (code only the shell reaches) or on a Tauri crate in the core's dependency tree.

**B48** — `tests/command_payloads_refuse_unknown_fields.rs` enforces BE-7: the WebView is outside the trust boundary, so a misspelt or extra field fails instead of being dropped.

## Domain

**B6** — New code uses the term confirmed in `docs/ubiquitous-language.md`, even where the code of today has another name (recorded there as a discrepancy); the rename is scheduled.

**B7** — The factories of BE-12 are `new()`, which validates and generates the id, and `with_id()`, which validates and takes the id given. A value object has a validating factory too.

**B45** — An SQL predicate on a group of an enum's variants builds its list from the enum's method (BE-13, `ProcedureStatus::is_blocking`), never from the stored strings written by hand.

**B46** — A read model (BE-14, `UnreconciledProcedure`) is not a term of the glossary: the business concept it shows (the open procedure, BAS-112) is defined once, and every read model of it uses that definition (B45).

## Services and use cases

**B15** — The event a context publishes (BE-20) is named `{Domain}Updated`.

**B24** — Except BE-19: sqlx types appear in a use case's `sqlx_uow.rs` (B26) and in a test module (owner, #720).

**B26** — A use case's unit of work (BE-18, ADR-003): the traits are declared in the use case's folder and implemented in its `sqlx_uow.rs`, over `SqlxTransactionManager` of `shared/infrastructure/uow.rs`. A write to one aggregate uses none: its repository's `save()` is atomic. Except BE-18, case 2: linking a refund and undoing the link write procedures only, yet they use the unit of work of `overpayment` (REF-253, REF-256). Cancelling a recorded refund writes to three contexts and needs that unit of work anyway.

## Persistence

**B27** — An identifier known only at run time is wrapped in `AssertSqlSafe`, never built from user input (BE-25). `just clean-db` wipes and re-migrates the dev database.

**B49** — A migration is reviewed in the range that adds it (the branch, or a batch sweep's tag range); one already merged is not judged again (owner, 2026-10-10).

**B50** — The repair BE-27 asks for is a `PreMigrationStep` (`shared/infrastructure/db.rs`): it repairs the rows, or logs, before the migration runs, which rows would fail and why, within B44.

**B51** — No table has a trigger or a cascade (ADR-011). A support table has no foreign key either: every read leaves out a row whose object is gone, and the cleanup of the table's shared module removes that row at the next start. A cleanup that fails is logged and does not stop the start. A row that belongs to an object, a label to its bank account, is deleted in the transaction that deletes the object.

## Logging

**B30** — The `target:` of a log call (BE-29) is a constant of `shared/infrastructure/logger.rs` (`BACKEND`, `FRONTEND`).

**B44** — What BE-30 forbids here: a log call's field values hold nothing DGR-032 forbids: no name, no SSN, no IBAN beyond its last four, no amount. Naming the field in the message (`"Fetching patient by SSN"`) is fine; log a presence boolean (`has_ssn = ssn.is_some()`), the last four characters of an IBAN, an id, a count, or nothing. Nor a parsed document line or row, Debug-formatted: its text can name the payer. `scripts/privacy-check.py` checks `tracing::*!`, `logger.*` and `console.*` in the hooks and CI for an SSN, an IBAN, a patient's name and (in Rust) a line or row named `l`, `line(s)`, `row(s)`, `*_line(s)`, `*_row(s)`; it also rejects an SSN or IBAN with valid check digits anywhere in the tree. An amount, a balance or any other name in a log call is the backend reviewer lane's to find: no pattern tells it from a count or a column index.

## Common rules

**B0** — BE-1, the layout.
**B1** — BE-1.
**B2** — BE-24.
**B3** — BE-6; the command registry is `shared/infrastructure/specta_builder.rs`.
**B4** — BE-11.
**B38** — BE-1.
**B39** — BE-1.
**B40** — BE-1.
**B41** — BE-1: `infrastructure/` is flat.
**B42** — BE-1.
**B43** — BE-1.
**B5** — BE-15.
**B8** — BE-9.
**B9** — BE-9.
**B10** — BE-18.
**B11** — BE-9.
**B12** — BE-9.
**B37** — BE-10.
**B13** — BE-2.
**B14** — BE-2.
**B16** — BE-6.
**B17** — BE-6.
**B18** — BE-3.
**B19** — BE-1.
**B20** — BE-20.
**B21** — BE-6.
**B22** — BE-1.
**B23** — BE-1 (every context has a service), BE-16 and BE-17.
**B25** — BE-20.
**B28** — BE-29.
**B29** — BE-29.
**B31** — BE-8, BE-21 and BE-22, built as [`error-model.md`](error-model.md) says.
**B32** — BE-40.
**B33** — TE-5 (`rules/tests.md`).
**B34** — TE-1 and TE-3.
**B35** — TE-1.
**B36** — TE-1.
