# Contracts — format and rules

A contract (`docs/contracts/{domain}-contract.md`) is the wire record of one facade's
commands: what the frontend calls, with which arguments, what comes back and how
it fails, so both sides build the same shape. It is only the interface between the two, not
tied to the spec (owner, 2026-12-23): a command, an error or an event needs no spec rule, and
names one where that helps. The agent writes or amends it, and `contract-reviewer` checks it
before anything is built from it (owner, 2026-10-18).

## Rules

- **One contract per facade** — the commands one screen or one flow works with, whatever
  bounded contexts they write and wherever their code lives (owner, 2026-10-24). A command
  is in exactly one contract; a gateway calling several contracts is expected.
- **Frontend-callable commands only**: what the UI calls, a read included. Internal logic
  (background jobs, startup tasks, schedulers) is no command. One unclear on who triggers it
  is asked, never classified internal silently.
- **Errors are exhaustive and named** — every failure the frontend can receive is a variant
  (`NotFound`, `InvalidStatus`); a catch-all (`DatabaseError`, `Unknown`) only beside them.
  The Errors column lists wire-visible codes, with a spec rule when it helps
  (`ProcessAlreadyRunning (ORD-113)`); Rust type names (`*Error` enums, composites) stay out
  (`docs/error-model.md` says how they are built).
- **Shared types** — business meaning only: `snake_case` fields, `PascalCase` names, no
  storage types, `Option<>` or derives. **Events** are those the commands publish.
- **An amendment** appends new commands and updates changed rows; a command is never
  removed silently. Each change adds a Changelog line (the section added where missing).

## Format

```markdown
# Contract — {Domain}

> Domain: {domain}

## Commands

| Command           | Args                        | Return       | Errors                       |
| ----------------- | --------------------------- | ------------ | ---------------------------- |
| `snake_case_name` | `ArgStruct { field: Type }` | `ReturnType` | `ErrorVariant`, `OtherError` |

## Shared Types

\`\`\`rust
// Business-level struct — no derives, no Option, no storage detail
struct EntityName {
field_name: FieldType,
}
\`\`\`

## Events

| Event        | Payload       |
| ------------ | ------------- |
| `event_name` | `PayloadType` |

## Changelog

- {YYYY-MM-DD} — #{issue}: {what changed}
```
