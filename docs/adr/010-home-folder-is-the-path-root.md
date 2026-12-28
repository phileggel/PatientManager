# ADR 010 — The home folder is the root of the paths a command accepts

**Date**: 2026-12-22
**Status**: Superseded by ADR-012

## Context

Commands that read or write a file the user picked receive its path from the WebView, which can forge it. Each path is therefore resolved and checked against a root before use. A sweep noted how wide that root is: with the whole home folder allowed, a forged call can read any `.xlsx` or `.pdf` there, and create or replace any `.gz` or `.txt`.

## Decision

**The root stays the user's home folder, minus the application's own data and log folders** (owner, 2026-12-14). The extension and the kind of file are checked too, and a link at the destination is refused.

A forged call first needs foreign code running in the WebView. The content policy allows the application's own scripts only, the renderer has no file permission, and no screen renders HTML it received.

**Alternatives considered:**

- _A few folders_ (Documents, Downloads, Desktop): refuses the backups people keep elsewhere, a synchronised folder for instance, with an error they cannot act on.
- _The native dialog opened by the backend_, which hands the command a path the WebView never sees: closes the gap, but every import and export changes on both sides, and so does the E2E, which replaces the dialog in the WebView.

## Consequences

- **Pros**: a user picks a file anywhere in their home; one rule for every command.
- **Cons**: foreign code in the WebView would reach those files, and could export the whole database, unencrypted, to any folder of the home, or stage another in its place. The choice is to be made again if the content policy is loosened, if the renderer gets a file permission, or if a screen renders received HTML.
