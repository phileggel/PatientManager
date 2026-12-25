# Backend Rules

What this project adds to daneel's common rules (`rules/backend.md` of `app@daneel`, BE-n), read first. A rule marked `except` departs from the one it names. A rule is generic: what an ADR decides stays in the ADR (owner, 2026-12-25). For the DDD concepts, see [ddd-reference.md](ddd-reference.md).

Rule numbers (B0, B1, …) are stable IDs, never reused: the code cites them. A rule that became common is listed in § Common rules, with the rule that replaces it, while something still cites its number. Numbers up to B51 are taken, whether or not the rule is still here (#1090).

## Structure

**B47** — The `app` feature (BE-4), on by default, also holds the event forwarder to the window and the frontend log command. The rest links into any other adapter (the command line, an MCP server); a type an adapter and the core both use is the core's, in its module's `dto.rs`. `scripts/core-without-tauri.sh`, run by `just harness` and by CI, fails on a warning in the core-only build (code only the shell reaches) or on a Tauri crate in the core's dependency tree.

## Domain

**B7** — The factories of BE-12 are `new()`, which validates and generates the id, and `with_id()`, which validates and takes the id given. A value object has a validating factory too.

**B45** — An SQL predicate on a group of an enum's variants builds its list from the enum's method (BE-13, `ProcedureStatus::is_blocking`), never from the stored strings written by hand.

## Services and use cases

**B15** — The event a context publishes (BE-20) is named `{Domain}Updated`.

**B24** — Except BE-19: sqlx types appear in a use case's `sqlx_uow.rs`, which implements its unit of work (ADR-003), and in a test module (owner, #720).

## Persistence

**B27** — An identifier known only at run time is wrapped in `AssertSqlSafe`, never built from user input (BE-25). `just clean-db` wipes and re-migrates the dev database.

**B49** — A migration is reviewed in the range that adds it (the branch, or a batch sweep's tag range); one already merged is not judged again (owner, 2026-10-10).

## Logging

**B30** — The `target:` of a log call (BE-29) is a constant of `shared/infrastructure/logger.rs` (`BACKEND`, `FRONTEND`).

## Common rules

**B0** — BE-1, the layout.
**B18** — BE-3.
**B20** — BE-20.
**B21** — BE-6.
**B22** — BE-1.
**B31** — BE-8, BE-21 and BE-22, built as [`error-model.md`](error-model.md) says.
