# ADR 003 — Unit of Work for cross-aggregate atomicity

**Date**: 2026-04-28
**Status**: Accepted — supersedes ADR-002

## Context

Some operations write to several aggregates, often of several bounded contexts, and must
succeed or fail as one. Written as sequential calls, a failure midway leaves the data partly
written. Settling a fund payment group against the bank was the first such case: the
procedures of the group, then the group's status. A use case may not depend on the database
library either: its atomicity could then not be tested without a real database.

## Decision

Adopt the **Unit of Work pattern**: one shared transaction manager that knows no aggregate,
and one unit of work per atomic operation. The use case that needs it declares the unit of
work and the means to run it. Neither the shared code nor a bounded context may join two
contexts, and a use case imports no other: the use case is the one home left.

- The unit of work names only the writes its operation makes. The use case sees its
  abstraction alone; the implementation, beside it, is the one place under the use cases that
  knows the database.
- It reuses the writes the repositories already own.
- The operation is committed when it succeeds and rolled back when it fails.
- Reads stay outside it: a read inside would wait for the connection the transaction holds.
- Events are announced by the services that own them, once the write is committed.

Alternatives set aside:

- **The database connection given to the use cases**: an infrastructure dependency where none
  is allowed, and no unit test without a database.
- **Events and eventual consistency**: not where the spec requires atomicity; where an
  operation allows best-effort recording, it is the simpler choice.
- **One global unit of work over every repository**: it couples all the bounded contexts.
- **One generic manager shared by every use case**: a use case could not hold it without
  becoming generic itself.

## Consequences

- **Pros**: a use case is tested with a double of its unit of work; a failure between two
  writes can be forced in a test, and shown to apply neither; opening, committing and rolling
  back are in one place; no query is written twice.
- **Cons**: two use cases that make the same writes each declare their unit of work; a
  repository's write has a second way in, on a transaction the caller holds; the database is
  named in one place under the use cases, an exception the backend rules carry (B24).
