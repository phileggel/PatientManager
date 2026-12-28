# ADR 012 — The home folder is the root of a path, unless the backend's own dialog gave it

**Date**: 2026-12-28
**Status**: Accepted — supersedes ADR-010

## Context

Commands that read or write a file the user picked receive its path from the WebView, which can forge it. ADR-010 therefore refuses every path outside the user's home folder. That also refuses an external disk, the best place for a backup when the computer breaks down, and an automatic backup writes there every day with nobody watching (#1244).

## Decision

**A path the WebView sends, for every other command, stays under the user's home folder, minus the application's own data and log folders**, with ADR-010's checks: the extension, the kind of file, no link at the destination.

**The folder of the automatic backup, the file of an export and the file of a restore are picked in a native dialog the backend opens**, anywhere the computer reaches, the application's own folders aside. The path never goes through the WebView: it cannot name one, only ask for the dialog. The backend keeps the folder of the automatic backup itself.

**Alternatives considered:**

- _Any disk, the path still coming from the WebView_: foreign code there could write the whole database, unencrypted, anywhere.
- _Every import and export through the backend's dialog_: safer still, but every screen that picks a file changes, for files people keep in their home.
- _The home folder only_: the backups are lost with the computer, unless the user has a synchronised folder.

## Consequences

- **Pros**: a backup can leave the computer; foreign code in the WebView can no longer export the database, or stage another in its place, without the user seeing a dialog.
- **Cons**: two ways to pick a file; the E2E tests need a way to answer the backend's dialog, compiled out of the released application. For the other commands, ADR-010's reserve holds: the choice is to be made again if the content policy is loosened, if the renderer gets a file permission, or if a screen renders received HTML.
