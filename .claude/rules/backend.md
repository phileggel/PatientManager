---
paths: src-tauri/**/*.rs
---

Before writing or changing backend code, read `docs/backend-rules.md` (B rules) and `docs/ddd-reference.md`; when an error type is involved, also `docs/error-model.md`; for a test (`<file>_tests.rs` or an inline `mod tests`), also `docs/test-rules.md`; when a Tauri command's arguments, return or errors change, its contract (`docs/contracts/README.md`). Architecture rules A1–A10, B18 and B24 (`just arch-check`) check part of them.
