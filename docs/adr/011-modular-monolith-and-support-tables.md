# ADR 011 — A modular monolith, whose support tables name the core without a foreign key

**Date**: 2026-12-24
**Status**: Accepted

## Context

Two import use cases each owned a table: the procedure type remembered for an amount of the Excel workbook, and the fund remembered for a label of the bank statement. A use case owns no state, and no other module may import one, so the deletion of a procedure type or of a fund could not remove the rows that named it. A database trigger, which no Rust code shows, removed the labels of a deleted bank account.

Where such rows belong, and who removes them, had no answer without saying what the parts of the application are to each other.

## Decision

**The application is a modular monolith** (owner, 2026-11-08): one executable and one database, split into contexts. A context owns its tables. Contexts name each other's objects by id. What crosses them is an explicit call, made by a use case to their services, or an event a context publishes. No effect is hidden in the database: no trigger, no cascade.

**The core keeps its foreign keys, those between contexts included** (a procedure to its fund, for instance). They are an accepted exception to the split: they give the refusal to delete what is in use.

**A support table holds what helps an action and that no rule of the core needs**, here what the imports remember. It belongs to a shared module, which a context and a use case may both call, and names the core without a foreign key. A row whose object is gone is left out by every read, and removed when the application starts; a removal that fails is logged and does not stop the start. A label also belongs to its bank account: the account's deletion deletes it, in one transaction, and none is saved for an account that is gone.

For the labels, this replaces a reason ADR-009 gives: a rejected label still has no fund and no stored sentinel, but no foreign key refuses one any more. The rest of ADR-009 holds.

The two parts are one decision: where a support row belongs, and why nothing in the database removes it, follow from what the contexts are to each other.

**Alternatives considered:**

- _No foreign key between contexts at all_, the strict split: each refusal to delete what is in use would rest on a count made in Rust, which a write made meanwhile escapes.
- _A foreign key with a cascade, or a trigger_: the row goes at once, but by an effect no code shows, and a helper's row can refuse a deletion the core allows.
- _Each context holds the table that names its object_: the deletion is explicit and immediate, but a context then stores the vocabulary of an import, an amount of a workbook or a label of a statement.
- _Each deletion calls the shared module_: nothing waits for the next start, but every new support table changes the deletions of the core. It is kept for the bank account alone, whose labels belong to it.

## Consequences

- **Pros**: a deletion in the core never depends on a helper; a new support table touches no context; what a deletion does is read in one place.
- **Cons**: a row that names nothing stays until the next start, so a read that forgets its filter shows it; the database no longer refuses a support row that names nothing; the contexts could not be moved to separate databases without giving up the core's foreign keys.
