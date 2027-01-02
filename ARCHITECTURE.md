# ARCHITECTURE.md

> Project-specific architecture overview for **PatientManager**. Complements the rule docs (`docs/backend-rules.md`, `docs/frontend-rules.md`, `docs/ddd-reference.md`, `docs/error-model.md`, `docs/test-rules.md`, `docs/i18n-rules.md`, `docs/e2e-rules.md`). This doc is the **conceptual map**; the rule docs cover the **conventions**.

> **Read this when** you need to understand WHAT PatientManager does and HOW its pieces fit together.
> **Read the rule docs when** you need to know HOW we structure code.

> Domain vocabulary is authoritative in [`docs/ubiquitous-language.md`](docs/ubiquitous-language.md) — read before naming or reviewing any domain concept.

---

## What PatientManager is

A **single-user desktop app for a French medical practice**. It tracks patients, procedures (medical acts), and three reconciliation flows that close the loop between what was billed, what was paid by health funds, and what landed in the practitioner's bank account.

The three reconciliation flows in plain terms:

- **Excel import** — monthly procedure data ingested from the practitioner's accounting spreadsheet.
- **Fund payment reconciliation** — match PDF statements from French health funds (Sécurité sociale, mutuelles) against procedures in the database.
- **Bank statement reconciliation** — match bank credit lines from the practitioner's bank statement against confirmed fund payments.

The two reconciliation windows differ on purpose (cards for a fund's statement, a list for the bank's) and share no component: their lines are different domain objects.

Primary locale **fr-FR**; secondary **en-GB**. PDF parsing is French-format-specific (DD/MM/YYYY dates, comma decimals, accented patient names).

---

## Stack

- **Tauri 2** desktop app — Rust backend + React 19 + TypeScript frontend, single executable.
- **SQLite** via `sqlx` (compile-time query verification). No other database.
- **IPC via Specta** — `src/bindings.ts` is **auto-generated**, never edit. Run `just generate-types` after Tauri-command changes.
- **FE state**: Zustand (`src/infra/cache/store.ts`).
- **i18n**: `react-i18next`, locales under `src/i18n/locales/{fr,en}/`.

---

## The three core business flows

### 1. Excel import

Source: practitioner's monthly accounting spreadsheet (`.xlsx`). Spec: `docs/spec/core/excel-import.md`.

**Two-phase**: `parse_excel_file` → `execute_excel_import`. Parsing generates session-only `procedure_type_tmp_id` UUIDs; re-parsing would regenerate them and break the user's type-mapping choices, so a type mapping holds for the parse that produced it, and `execute_excel_import` receives both (EXI-070). Between them, `read_excel_sheets_to_import` tells what the import would delete, and the import refuses to delete more than the user confirmed (EXI-173, EXI-174).

**Patient dedup priority**: SSN if valid, else case-insensitive Unicode-aware name match (EXI-080); a row whose name several persons can have is reported, not imported (EXI-033, `workbook_patients.rs`).

### 2. Fund payment reconciliation

Source: PDF payment statement from a health fund. Specs: `docs/spec/core/fund-payment-manual-match.md`, `docs/spec/core/fund-payment-auto-match.md`.

Parses the PDF into `NormalizedPdfLine`s grouped by the total line that closes them (two groups may share fund and date), matches against unreconciled procedures via exact-amount + closest-amount heuristics (the matching algorithm skips procedures with `billed_amount = None`), and creates a `FundPaymentGroup` per group. Anomalies (`FundMismatch` / `AmountMismatch` / `DateMismatch`) surface to the user for resolution via correction actions. A post-reconciliation summary PDF is rendered backend-side from a FE-pre-resolved payload (ADR-006).

### 3. Bank statement reconciliation

Source: PDF bank statement from the practitioner's bank. Specs: `docs/spec/core/bank-statement-auto-match.md`, `docs/spec/core/bank-statement-manual-match.md`.

Parses bank credit lines, resolves fund labels via `BankFundLabelMapping` (user-trained per bank account; ADR-009, ADR-011), matches each line to a `FundPaymentGroup`. Confirmed matches create `BankEntry` rows and **lock** the fund payment group (`is_locked = true`). Direct payments (cash/check/card) follow a separate manual-match flow that links bank transfers directly to procedures.

The auto-match flow runs through an **ephemeral draft-recompute engine** (BAS-060–069): after parsing, `compute_bank_statement_reconciliation` derives a per-line draft (status + ranked candidates + heuristic fund suggestion) as a _pure function_ of the parsed statement plus an ordered list of correction commands (link-fund / assign-groups / acknowledge-remainder). The frontend recomputes the draft with the corrections made so far, which the engine replays in order (BAS-064A) — the draft is never persisted; `validate_bank_statement_reconciliation` recomputes server-side then commits (upserts mappings, creates one `BankEntry` per assigned group, locks groups). This handles composite credits (one line → N groups, plus an acknowledged untracked remainder). For funds that never issue a bordereau (e.g. RATP), a line can instead be settled from the fund's **open procedures** (assign-procedures correction, BAS-112–117): validate then births the missing `FundPaymentGroup` and settles it in the same pass. The UI, described by its mocks, is a two-screen flow: label→fund association first (one row per distinct label), then a document-order settlement list with per-line correction dialogs.

---

## Bounded contexts

Each context owns a piece of the domain. **No cross-context imports**; cross-context coordination lives in `use_cases/`.

- **Patient** — `src-tauri/src/context/patient/`
  Patient records. Entity: `Patient`.
- **Fund** — `src-tauri/src/context/fund/`
  Health funds and their payment groups. Entities: `Fund`, `FundPaymentGroup`, `FundPaymentLine`.
- **Procedure** — `src-tauri/src/context/procedure/`
  Medical acts, type catalog, refund records. Entities: `Procedure`, `ProcedureType`, `ProcedureRefund`.
- **Bank** — `src-tauri/src/context/bank/`
  Bank accounts and transfers. Entities: `BankAccount`, `BankEntry`.

Each context exposes its public surface via `mod.rs` (daneel's BE-1, BE-2). Code outside it imports `crate::context::<context>::<Item>`, never a path inside the context; `api.rs` holds only its Tauri commands.

---

## Use cases (cross-context orchestrators)

Use cases may import from contexts; never from another use case. Today only `app.rs` subscribes to the events, to refresh the window; ADR-011 says what may cross contexts.

- **`procedure_orchestration`** — Procedure CRUD + patient tracking + the direct payment recorded with the procedure (`direct_payment.rs`), written as one (#705) + FK validation; the deletion of a procedure type, a fund or a patient, refused while procedures use it. (spec: `docs/spec/core/procedure-orchestration.md`)
- **`excel_import`** — Procedure + Patient + Fund + ProcedureType from `.xlsx`. A refused month names what blocks it, read across Fund, Bank and Procedure (`blocked_months.rs`). (spec: `docs/spec/core/excel-import.md`)
- **`fund_payment_reconciliation`** — PDF-driven auto-reconciliation: parse PDF → match procedures → create groups. `statement_copy/` makes the anonymised copy of a statement for support, read by the same parser. (specs: `docs/spec/core/fund-payment-auto-match.md`, `docs/spec/core/statement-copy.md`)
- **`fund_payment_manual_management`** — Manual CRUD on fund payment groups from the FundPaymentManager page (list delete, Add panel create, Edit modal update). Coordinates group lifecycle + linked procedure statuses. (spec: `docs/spec/core/fund-payment-manual-match.md`)
- **`fund_payment_report_pdf`** — Post-reconciliation summary PDF; FE pre-resolves all strings (ADR-006). (spec: `docs/spec/core/fund-payment-report.md`)
- **`bank_statement_reconciliation`** — BankEntry ← bank PDF ↔ FundPaymentGroup. (spec: `docs/spec/core/bank-statement-auto-match.md`)
- **`bank_manual_match`** — BankEntry ↔ FundPaymentGroup (Fund flow) / Procedure (Direct flow). (spec: `docs/spec/core/bank-statement-manual-match.md`)
- **`overpayment`** — Refund cascade across Procedure + Fund + Bank, and the link of a negative line to the procedure it takes back. (spec: `docs/spec/core/overpayment.md`)
- **`patient_duplicates`** — Patients of the same name or a close one listed as pairs; a patient recorded by hand is compared with them first, and the user asked; a merge moves the procedures and deletes the other patient in one unit of work (ADR-003); a dismissal is kept by the patient context. (specs: `docs/spec/core/patient-duplicates.md`, `docs/spec/core/patient.md`)
- **`db_backup`** — an export, a restore, and the automatic backup of each day of use (`automatic.rs`), whose folder and last files are kept in a file beside the database (`shared/infrastructure/automatic_backup_record.rs`). The backend opens the dialogs and keeps what is picked (`dialogs.rs`, ADR-012). The work on the files is `shared/infrastructure/db_backup.rs` (SQLite `VACUUM INTO` + gzip; pending-import for Windows file-locking; `export_leftover.rs` removes at the next start what an interrupted export left in the chosen folder). (spec: `docs/spec/core/db-backup.md`)
- **`diagnostic_report`** — a text report on the installation (version, migrations, database checks, row counts, last log lines, the screens' included) with no patient data, and what failed at start-up with its failure report; the log is emptied when the version changes. (spec: `docs/spec/core/diagnostic-report.md`)

---

## Key invariants

The non-obvious facts that constrain future work — things you'd never guess from code alone.

### Backend

- **`src/bindings.ts` is auto-generated** from Rust types via Specta. Never edit by hand. Regenerate with `just generate-types`.
- **`src-tauri/src/shared/domain/` holds the domain rules several contexts share**: the date a form sends (`iso_date`, PRO-125, FPM-200, REF-045, BSM-020), a text folded for comparing and ordering (`folded_text`, PDU-010, BAS-041A), and the id of the reserved procedure type (`reserved_procedure_type`, PRO-263).
- **`src-tauri/src/shared/infrastructure/import_memory/` holds what the imports remember** (ADR-011): the procedure type of an Excel amount (`excel_amount_type_mapping`) and the fund of a bank statement label (`bank_fund_label_mapping`). `app.rs` starts its cleanup, which removes the rows naming a deleted type or fund (EXI-251, BAS-041E); a deleted bank account takes its labels at once (BAS-046).
- **`src-tauri/src/shared/infrastructure/specta_builder.rs` is the ONLY Tauri command registry.** A `#[tauri::command]` not collected here is invisible to the FE.
- **A PDF is read in another process** (`src-tauri/src/shared/infrastructure/pdf_apart.rs`): the library can end the process it runs in, so `main` first looks whether the program was started to read one. `read_apart` is the only way a command reads a PDF.
- **The application core builds without Tauri** (B47). Tauri is the `app` feature of the crate, on by default: the `api.rs` adapters, `src-tauri/src/app.rs` (the window's composition root) and the command registry. Contexts, use cases and persistence build without it (`bash scripts/core-without-tauri.sh`); a type both sides use lives in the module's `dto.rs`.
- **Procedure lifecycle**:
  `None → Created → {Reconciled, PartiallyReconciled, DirectlyPaid} → {FundPaid, PartiallyFundPaid}`,
  plus refund branches `Overpaid` / `OverpaymentRefund` (REF-160 / REF-090) and import variants `ImportDirectlyPaid` / `ImportFundPaid`.
  A procedure with a "blocking status" (reconciled or paid) **cannot be deleted** without first un-reconciling (PRO-030A, REF-220, REF-230). One cash payment that pays a single procedure is the exception: it is recorded, corrected and deleted with it (PRO-360 to PRO-368).
- **Patient name dedup is Unicode-aware**: comparison happens in Rust via `str::to_lowercase()`, not SQLite `LOWER()` which is ASCII-only. EXI-080 symmetry holds across accented characters.
- **Reserved sentinel `procedure_type.id = "import-pdf"`** (displayed as "Import" in the UI). Hidden from the type-management UI, protected against add/update/delete. Used when the fund-PDF reconciliation flow has to create a procedure for an unmatched line, and proposed by the Excel import for an amount with no remembered type (EXI-252).
- **Technical accounts**: `cash-account-default`, `check-account-default`, `card-account-default` — the accounts a patient's direct payment of each type is recorded on, never listed or chosen (`BankAccountType`, BAC-050A to BAC-056, BSM-026).
- **Typed errors**: [`docs/error-model.md`](docs/error-model.md).
- **`sqlx-mysql` is compiled in** via `sqlx-macros` even though we use SQLite only. The dead-code `rsa` dep has a Marvin timing CVE (RUSTSEC-2023-0071) — tracked as techdebt; not invoked at runtime.

### Frontend

- **Locale**: fr-primary, en-secondary. Every visible string flows through `t()` (F24 covers `aria-label`, `placeholder`, `title`, etc. too).
- **Currency / date rendering**: canonical helpers in `src/ui/format/formatters.ts` (`useFormatters().formatCurrency` / `formatDate`). Hand-rolled `Intl.NumberFormat("fr-FR", …)` is forbidden.
- **Where `commands.*` is called**: a feature's gateway or store only (F3).
- **Two feature layout generations coexist** (Layer-first → Feature-first/gold). New features follow gold; existing features migrate bit-by-bit per `loop.md` § 6. See [Feature layout](#feature-layout) below.
- **Event-driven state sync**: backend publishes `{Domain}Updated` events on every mutation; `src/infra/cache/sync.ts` receives them with Tauri's `listen()` and updates `useCacheStore` (Zustand singleton at `src/infra/cache/store.ts`, bootstrapped by `useCacheSync()`); it passes `procedure_updated` and `banktransfer_updated` on as window events, for the views that read outside the cache. Event names: grep `BusTopic` (backend) or `listen(` (frontend).

### Data & infra

- **Migrations are sqlx-managed**: no `BEGIN`/`COMMIT` in `migrations/*.sql` (sqlx wraps each in a transaction). Apply with `just migrate`; regen the offline query cache with `just prepare-sqlx`; nuke + re-apply locally with `just clean-db`.
- **Dev binaries live under `src-tauri/dev/`** and never ship in production. They are NOT placed in `src-tauri/src/bin/` — Tauri's NSIS bundler walks that directory on disk and fails on phantom `.exe` candidates (CI guards this; see gh#41).
  - `generate_bindings` — regenerates `src/bindings.ts` from Specta types. Run via `just generate-types`.
  - `generate_fixtures` (feature `dev-fixtures`) — inverse of import parsers; writes fixture `.xlsx` / `.pdf` artifacts under `src-tauri/tests/fixtures/{surface}/`. `just statement-copy-pdf` makes a PDF from the anonymised copy of a statement, outside the repository.
- **Import codec pattern**: each import surface (Excel, fund-PDF, bank-PDF) has a single typed contract with two peer consumers — the production parser and the dev generator — wired for round-trip equality (`parse(generate(scenario)) == scenario`). See `docs/spec/core/import-codec-fixtures.md`. The round-trip integration tests live under `src-tauri/tests/codec_round_trip*.rs` and only compile under `--features dev-fixtures` (CI workflow: `.github/workflows/codec-gate.yml`).

---

## Architecture decisions

Listed in [`docs/adr/README.md`](docs/adr/README.md).

---

## Data flow

```
Component
  └─ Hook (state, useMemo, callbacks)
       └─ Gateway (commands.* — positional args, matches bindings.ts exactly)
            └─ Tauri IPC
                 └─ Rust api.rs handler  → Result<T, {BC}Error | {UseCase}Error>
                      └─ Service / Orchestrator
                           └─ Repository (sqlx, Arc<dyn Trait>)
                                └─ SQLite

Backend publishes {Domain}Updated event
  └─ Frontend useEffect listener
       └─ Store updated → UI re-renders
```

---

## Feature layout

Two generations coexist. The **bit-by-bit rule** applies (`loop.md` § 6): new features follow gold; existing features stay in their current generation unless a touched-file edit naturally folds the migration in under the 50-LOC / locality / mechanical gates.

- **Layer-first (old, do not replicate)** — folders by kind (`api/`, `presentation/`, `hooks/`, `ui/`).
  Today: `excel-import`, `procedure`, `dashboard`, `bank-statement-match`.
- **Feature-first (gold)** — `gateway.ts` at root + sub-feature directories with colocated component + hook + test.
  The others, `shell` aside (F0); `bank-account` is the reference.

The tree is daneel's FE-1, with **F0** in `docs/frontend-rules.md`.

---

## Where to find things

| Need                            | Look at                       |
| ------------------------------- | ----------------------------- |
| Domain vocabulary               | `docs/ubiquitous-language.md` |
| Common rules, all layers        | `rules/` of `app@daneel`      |
| Backend rules, this project's   | `docs/backend-rules.md`       |
| DDD concepts + error categories | `docs/ddd-reference.md`       |
| Typed-error model how-to        | `docs/error-model.md`         |
| Frontend rules, this project's  | `docs/frontend-rules.md`      |
| i18n conventions                | `docs/i18n-rules.md`          |
| Frontend visual proof           | `docs/visual-proof-rules.md`  |
| Test rules, this project's      | `docs/test-rules.md`          |
| E2E rules, this project's       | `docs/e2e-rules.md`           |
| Per-feature business rules      | `docs/spec/core/*.md`         |
| Architecture decisions          | `docs/adr/*.md`               |
| Backlog and recorded smells     | GitHub issues, this board     |
