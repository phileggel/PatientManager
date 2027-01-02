# PatientManager - Command Runner
# Install just: https://github.com/casey/just

# A recipe that takes `*ARGS` passes them as `"$@"`, so a quoted argument stays one (FLOW-050).
set positional-arguments

# The throwaway database the SQLx tooling connects to (schema only, never the
# application's database: the app reads no DATABASE_URL). Same path as
# scripts/check.py (SQLX_CHECK_DB). Set DATABASE_URL to point the recipes
# elsewhere, as CI does (tauri-ci's setup-sqlx).
sqlx_db_url := env("DATABASE_URL", "sqlite:" + justfile_directory() + "/src-tauri/.local/dev_check.sqlite")

# List all available commands
default:
    @just --list

# Run fast quality check (lint/format only, no tests)
check:
    python3 scripts/check.py --fast

# Run full quality check (tests + build + lint)
check-full:
    python3 scripts/check.py

# What /app:release runs before it cuts the release
release-check:
    python3 scripts/check.py --strict

# The owner publishes the newest draft release, checked and confirmed; denied to the agent
publish-release:
    bash scripts/publish-release.sh

# The owner takes the newest daneel: its version pinned, the plugins updated and checked; denied to the agent
update-daneel:
    python3 scripts/update-daneel.py

# ⚠️  Destructive: deletes the local branches whose remote one is gone, and stale remote-tracking ones
clean-branches:
    bash scripts/clean-branches.sh

stat: (_used "stat")
    cloc . --vcs=git

# CI's merge gate, locally, scoped to what the branch changed (scripts/harness.sh):
# commit messages, privacy, licences, architecture, doc map and script tests always; lint, build and tests for the touched layers; --coverage measures them against the floors
harness *ARGS:
    bash scripts/harness.sh "$@"

# Doc map and rule homes: every Markdown file in a location of docs/README.md, every rule ID defined once,
# every guide within its ceiling (guide-ceilings.json); --lower-ceilings follows the guides that shrank
rule-homes *ARGS:
    python3 scripts/rule-homes.py "$@"

# Patient data check over every tracked file (SSN, IBAN, names in logs, real data files)
privacy-check:
    python3 scripts/privacy-check.py

# Refuse a shipped dependency whose licence is outside licence-allowlist.json
licence-check:
    python3 scripts/licence-check.py

# One line in the usage log (logs/usage.log) for a recipe that runs no script of its own; scripts log themselves
_used RECIPE:
    @python3 scripts/usage_log.py used {{RECIPE}}

# Architecture rule A8, the project's own (scripts/arch-check.py); --write-allowlist only lowers the frozen debt
arch-check *ARGS:
    python3 scripts/arch-check.py "$@"

# Unit tests of the repository's own scripts
test-scripts: (_used "test-scripts")
    USAGE_LOG=off python3 -m unittest discover -s scripts/tests -p "test_*.py"

# Run pending migrations on the SQLx check database
# Prerequisite: sqlx must be on $PATH
migrate: (_used "migrate")
    @if [ -d src-tauri ]; then cd src-tauri && DATABASE_URL="{{sqlx_db_url}}" sqlx migrate run; else echo "ℹ skipping migrate (no src-tauri/)"; fi

# Regenerate SQLx offline query cache (run after schema or query changes).
# SQLX_OFFLINE=false forces online mode — projects that set SQLX_OFFLINE=true
# globally (in their .cargo/config.toml) still let `prepare` hit the live DB,
# which is its whole purpose. No-op for projects that haven't set SQLX_OFFLINE.
prepare-sqlx: (_used "prepare-sqlx")
    @if [ -d src-tauri ]; then cd src-tauri && SQLX_OFFLINE=false DATABASE_URL="{{sqlx_db_url}}" cargo sqlx prepare -- --tests; else echo "ℹ skipping prepare-sqlx (no src-tauri/)"; fi

# Auto-fix formatting and linting
format: (_used "format")
    @if [ -d src-tauri ]; then cd src-tauri && cargo fmt; else echo "ℹ skipping cargo fmt (no src-tauri/)"; fi
    @if [ -d src-tauri ]; then cd src-tauri && cargo clippy --fix --allow-dirty --quiet --all-targets && cargo clippy --fix --allow-dirty --quiet --all-targets --features dev-fixtures; else echo "ℹ skipping clippy (no src-tauri/)"; fi
    @if [ -f package.json ]; then npm run format:fix; else echo "ℹ skipping format:fix (no package.json)"; fi
    @if [ -f package.json ]; then npm run format:docs; else echo "ℹ skipping format:docs (no package.json)"; fi

# ⚠️  Destructive: deletes the SQLx check database and recreates its schema (never the application's data)
clean-db: (_used "clean-db")
    #!/usr/bin/env bash
    set -euo pipefail
    if [ ! -d src-tauri ]; then
        echo "ℹ skipping clean-db (no src-tauri/)"
        exit 0
    fi
    mkdir -p src-tauri/.local
    rm -rf src-tauri/.local/*
    cd src-tauri && DATABASE_URL="{{sqlx_db_url}}" sqlx database setup

# Start the application with hot reload
dev *ARGS:
    ./scripts/start-app.sh "$@"

# Regenerate Specta bindings: the project uses a dedicated binary for binding generation.
# The binary lives at `src-tauri/dev/generate_bindings.rs` (out of src/bin/ per
# gh#41 — Tauri's NSIS bundler walks src/bin/ and fails on phantom .exe entries).
generate-types: (_used "generate-types")
    cd src-tauri && cargo run --bin generate_bindings

# Regenerate dev fixture files for the import codec (IFC-033)
# Writes src-tauri/tests/fixtures/{surface}/{scenario}.{ext} + .expected.json.
# Optional SCENARIO arg: regenerate only that scenario.
regen-fixtures SURFACE='excel' SCENARIO='': (_used "regen-fixtures")
    cd src-tauri && cargo run --features dev-fixtures --bin generate_fixtures -- {{SURFACE}} {{SCENARIO}}

# Make a PDF from the anonymised copy of a fund payment statement (IFC-066), to import it.
# Both paths absolute; the PDF is refused inside the repository (IFC-067).
statement-copy-pdf COPY PDF: (_used "statement-copy-pdf")
    cd src-tauri && cargo run --features dev-fixtures --bin generate_fixtures -- fund-pdf-copy "$1" "$2"

# Generate frontend coverage report (outputs coverage/frontend/lcov.info)
coverage-fe: (_used "coverage-fe")
    npm run test:coverage

# Generate backend coverage report (outputs coverage/backend/lcov.info)
# Requires: cargo install cargo-llvm-cov + rustup component add llvm-tools-preview
# --features dev-fixtures compiles the codec round-trip integration tests in,
# so the workbook-coupled parser logic they exercise is measured instead of
# reported as uncovered (the fixtures live in src-tauri/tests/fixtures/).
# Inline #[cfg(test)] code is then stripped from the report: a file's own tests
# never count as covered logic.
coverage-be: (_used "coverage-be")
    mkdir -p coverage/backend
    cd src-tauri && SQLX_OFFLINE=true cargo llvm-cov --lib --tests --features dev-fixtures --lcov --output-path ../coverage/backend/lcov.info --ignore-filename-regex '(^|/)build\.rs$|/dev/generate_(bindings|fixtures)\.rs$|/dev/fixtures_(excel|fund_pdf|bank_pdf)/|/src/use_cases/overpayment/api\.rs$|/src-tauri/tests/'
    python3 scripts/coverage-strip-tests.py coverage/backend/lcov.info

# Check the coverage reports against the floors in coverage-gates.json (run coverage-fe / coverage-be first); --frontend or --backend for one layer
coverage-gate *ARGS:
    python3 scripts/coverage-gate.py "$@"

# Generate both coverage reports
coverage: coverage-fe coverage-be

# The ci-* recipes are the contract with the shared CI (phileggel/tauri-ci, quality.yml); each job's set-up is its.

# Frontend job (Node, `npm ci` done): lint, types, build, then the tests under coverage and their floor
ci-frontend:
    python3 scripts/check.py --frontend --skip-tests
    npm run test:coverage
    python3 scripts/coverage-gate.py --frontend

# Backend job (Rust, Linux packages, DATABASE_URL on the migrations' database): fmt, clippy, sqlx check, B47
ci-backend:
    python3 scripts/check.py --backend --skip-tests
    bash scripts/core-without-tauri.sh

# Coverage job, next to ci-backend's (cargo-llvm-cov installed): the Rust tests under coverage, and their floor
ci-coverage: coverage-be
    python3 scripts/coverage-gate.py --backend

# wdio.conf.ts builds the app in onPrepare (with tauri.e2e.conf.json); the shared E2E job keeps e2e-output/.
# E2E job on Linux (Rust, Node, the database, WebKitWebDriver, Xvfb, tauri-driver): the app driven on a virtual display, failure screenshots to e2e-output/
[linux]
ci-e2e:
    #!/usr/bin/env bash
    set -euo pipefail
    trap 'if [ -d screenshots/e2e-failures ]; then mkdir -p e2e-output && cp -R screenshots/e2e-failures e2e-output/; fi' EXIT
    env -u WAYLAND_DISPLAY GDK_BACKEND=x11 dbus-run-session -- xvfb-run --auto-servernum npm run test:e2e

# E2E job on Windows (Rust, Node, SQLX_OFFLINE, the Edge WebDriver of the WebView2 runtime on PATH, tauri-driver):
# the same in the runner's session, stopped at the first failing file (a session that cannot be created fails them all);
# on failure, the screenshots and the E2E build's log (E13, no patient data) to e2e-output/. CI only: run by Git Bash's sh.
[windows]
ci-e2e:
    E2E_BAIL=1 npm run test:e2e || { mkdir -p e2e-output; cp -R screenshots/e2e-failures e2e-output/ 2>/dev/null; cp "$LOCALAPPDATA/com.projectsf.patient-manager.e2e/logs/app.log" e2e-output/ 2>/dev/null; exit 1; }
