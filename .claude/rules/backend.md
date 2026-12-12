---
paths: src-tauri/**/*.rs
---

Before writing or changing backend code, read daneel's common rules (`~/.claude/plugins/cache/daneel/app/<version>/rules/backend.md`, the version in use), then `docs/backend-rules.md` (what this project adds) and `docs/ddd-reference.md`; when an error type is involved, also `docs/error-model.md`; for a test (`<file>_tests.rs` or an inline `mod tests`), also the common `tests.md` beside it and `docs/test-rules.md`; when a Tauri command's arguments, return or errors change, its contract (`docs/contracts/README.md`). The `Common rules` job checks part of them (`docs/workflow.md`).
