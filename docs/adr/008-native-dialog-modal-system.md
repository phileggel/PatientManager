# ADR 008 — Native `<dialog>` top layer for the modal system

**Date**: 2026-06-06
**Status**: Accepted

## Context

When this was decided, the application had three kinds of modal window, each with a stacking
number (z-index) of its own and none aware of the others. A window opened from another was
drawn behind it, and could not be used (#60). Raising one number settles one case: any nested
window must still outnumber what it opens over, and two windows of the same number collide.

## Decision

Every modal window is the **native HTML `<dialog>` element, opened as a modal**. The browser
draws it in its top layer, above any stacking number, and stacks nested windows in the order
they open. It also gives the backdrop, keeps the focus inside and handles Escape. A window
that existed before moved to it when its feature was next touched.

Alternative set aside: **windows moved to the end of the page, with one stacking number for
all** (the usual React libraries). More familiar and easier to adopt step by step, but its
discipline of numbers has to be kept forever, and windows of the same number still depend on
the order they were inserted.

## Consequences

- **Pros**: no stacking number between modal windows, so no collision when they nest; less
  code of our own for the backdrop, the focus and Escape; both shipped web views support it
  (WebKitGTK on Linux, WebView2 on Windows).
- **Cons**: every existing window had to move to the one primitive; the backdrop is styled in
  the browser's own way.
