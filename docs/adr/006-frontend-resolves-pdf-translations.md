# ADR 006 — Frontend pre-resolves all translations and formatting for the backend PDF renderer

**Date**: 2026-05-07
**Status**: Accepted

## Context

The PDF report of a fund payment reconciliation, built by the backend, holds texts in two
languages, amounts and dates. The frontend already owns a complete translation system, which
fills the variable parts of a sentence, and the platform's formats for amounts and dates. The
backend has neither.

## Decision

**The frontend owns every translated or locale-formatted string of the report; the backend
assembles, and never translates or formats.** The request carries the final strings. The
backend places them, breaks the pages and numbers them; what it checks is structural: a
required string that is empty, a length, a control character, the size of a list.

Alternatives set aside:

- **A table of translations in the backend**: complete by construction, but every text is
  written twice, free to drift apart without a sign.
- **The backend reading the frontend's translation files**: tried first, as it keeps one source for the texts. It needs a second
  implementation of the variable parts of a sentence, whose order changes with the language,
  and hand-written formats for amounts and dates; and the backend then depends on the shape of
  the frontend's files.

## Consequences

- **Pros**: one translation system in the application; a new language changes no backend
  code; the words of a sentence fall in the right order in each language.
- **Cons**: the request is wide, and the frontend must know the report's structure; no report
  can be made without the frontend, so not from a command line or a scheduled task; the
  backend prints strings it did not write, hence its structural checks.
