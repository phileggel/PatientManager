# Contract — Fund Payment Reconciliation

> Domain: fund-payment-reconciliation
> Backend module: use_cases/fund_payment_reconciliation
> Last updated by: #1039, 2026-12-24

## Commands

### `extract_pdf_text` — R2, FPA-060

Extracts raw text from a PDF at the given file path. The extracted text is passed unchanged to `parse_pdf_text`.

- **Args:** `file_path: String`
- **Returns:** `String`
- **Errors:** `PdfPathRejected`, `PdfExtractionFailed`, `PdfHasNoText` (the PDF opens but holds no text, FPA-060)

---

### `parse_pdf_text` — R2, R3, R28, FPA-032 to FPA-034, FPA-073, FPA-077

Parses raw PDF text into structured procedure groups. Groups are keyed on (fund, payment date). Tells the fund and the patient of each line apart (FPA-032 to FPA-034); a group with a line where it cannot, or with lines of several funds, has `is_read` `false` (FPA-073). Validates that the sum of line amounts matches the stated total per group (`is_total_valid`, R2), a group that could not be read aside, unless its total is not positive (FPA-077). Lines that cannot be parsed are counted and sampled (R28).

- **Args:** `text: String`
- **Returns:** `PdfParseResult`
- **Errors:** none — a line that cannot be parsed is counted (R28)

---

### `reconcile_and_create_candidates` — FPA-040 to FPA-042, FPA-050, FPA-051, FPA-055, FPA-056, FPA-110, FPA-160, FPA-244, R1, R3, R4, R5, R6, R7, R8, R9, R10, R29, FPA-054, FPA-065, FPA-070, FPA-072 to FPA-074, FPA-077

Runs the 8-pass matching algorithm and groups results into `FundPaymentGroupCandidate`s for user review. Combines reconciliation and candidate creation in a single call. A label names, by its fund number, else by its whole name, every recorded fund whose identifier holds the same words, case and accents ignored (FPA-055): a payment recorded under any of them is already imported (FPA-056). A negative-amount line is a `PerfectSingleMatch` with the waiting procedure it takes (FPA-041), else a `NotFoundIssue` (R29), with the procedures it may take back in `refund_sources` in place of `nearby_candidates` (FPA-160, REF-251, REF-252). A group already imported — a recorded fund-payment group has its fund, `payment_date` and `total_amount` — is set aside before the matching and named in `already_imported_groups` (FPA-051); `already_imported` is `true` when nothing else is left to reconcile (FPA-050) and `unread_groups` is empty (FPA-054).

- **Args:** `parse_result: PdfParseResult`
- **Returns:** `ReconcileAndCandidatesResponse` — includes `issue_count`, `blocking_issue_count`, `pdf_date_range` (what `get_unreconciled_procedures_in_range` is asked after the validation), `already_imported: bool`, `already_imported_groups` and `left_out_groups`, the PDF groups left out because their stated total is not positive (FPA-070), and `unread_groups`, those that could not be read (FPA-073, FPA-074): none of their lines is matched. A group that could not be read and whose total is not positive is in `left_out_groups` alone (FPA-077). A PDF whose every group is left out or could not be read is answered, not rejected (FPA-072): `candidates` and `matches` are empty and `already_imported` is `false`
- **Errors:** `PdfHasNoLine` (the PDF's text yields no PDF line, FPA-065), `DatabaseError`

---

### `check_split_into_procedures` — FPA-255, FPA-256, FPA-258

Checks a split of a `NotFoundIssue` line into procedures before the card accepts it: every refusal at once, the split's own and each part's at its position. Writes nothing.

- **Args:** `line: NormalizedPdfLine, parts: Vec<SplitPart>`
- **Returns:** `()`
- **Errors:** `SplitInvalid { reasons: Vec<SplitInvalidReason>, parts: Vec<Vec<SplitPartInvalidReason>> }`

---

### `create_fund_payment_with_auto_corrections` — FPA-052, FPA-055 to FPA-057, FPA-260, R3, R11, R12, R13, R14, R15, R16, R17, R18, R19, R29, FPA-075, FPA-076, FPA-210B, FPA-211, FPA-212, FPA-241, FPA-242, FPA-243, FPA-257, FPA-258, PRO-342A, PRO-343, PRO-343B

Creates fund-payment groups and applies user-validated auto-corrections atomically. What it records or corrects takes the recorded fund whose identifier is spelled as the label's number or name, else the first in alphabetical order (FPA-057); a fund is created only when none is the same (FPA-260). A written-off procedure is matched as any other (PRO-342A): paid in full it loses its write-off (PRO-343), left unpaid and still awaiting it keeps it (PRO-343B). Correction variants: `AmountMismatch` (R11), `DisputeAmount` (R12), `FundMismatch` (R13), `DateMismatch` (R14), `LinkProcedure` (R15), `CreateProcedure` (R16), `SplitIntoProcedures` (FPA-257, checked again by FPA-258), `LinkRefund` (FPA-241: the line's procedure is created and recorded as the source's linked refund, REF-253; its patient follows FPA-242). Unknown funds are resolved and created automatically (R17). Negative-amount procedures via `CreateProcedure` receive `Reconciled` status directly (R29). Rejects the batch when one of its payments is already imported (FPA-052).

- **Args:** `candidates: Vec<FundPaymentGroupCandidate>, auto_corrections: Vec<AutoCorrection>`
- **Returns:** `Vec<FundPaymentGroup>`
- **Errors:** `TotalAmountNotPositive` (FPA-075, answered before any write), `DisputedAmountCorrected { procedure_id }` (FPA-211, `DisputeAmount` and `AmountMismatch` on one procedure, answered before any read), `DisputedAmountOutOfRange { procedure_id }` (FPA-212, a paid amount below zero or not below the billed amount, nothing written), `SplitInvalid` (FPA-258, nothing written), and for a `LinkRefund` (FPA-243, nothing written) `RefundSourceLinkedTwice { procedure_id }`, `RefundSourceNotEligible { procedure_id }` (unknown, or REF-010), `LinkedLineNotNegative`; `PaymentAlreadyImported` (FPA-052, whatever the other candidates, or a `LinkRefund` whose payment is not among them; nothing written), `NoValidCandidatesAfterCorrections`, `ProcedureNotFound { procedure_id }` (a candidate's procedure, or a `LinkProcedure`'s, was deleted since the statement was read; nothing written, FPA-076), `NameEmpty` and `InvalidSsn` (a patient to create, nothing written), `FundInvalid { reasons: Vec<FundInvalidReason> }` (a fund to create, nothing written), `LineProcedureIdEmpty` (a candidate names an empty procedure, nothing written), `DatabaseError` (FPA-076, a write failed, nothing kept)

---

### `get_unreconciled_procedures_in_range` — R27, FPA-053

Returns procedures with no fund payment in the given date range, none written off (FPA-500, PRO-340). The caller's range counts the lines of the groups already imported (FPA-053). Used to display the post-validation unreconciled-procedures report.

- **Args:** `start_date: String, end_date: String`
- **Returns:** `Vec<UnreconciledProcedure>`
- **Errors:** `InvalidDateRange`, `DatabaseError`

---

### `export_and_open_fund_reconciliation_report_pdf` — FPR-011, FPR-013, FPR-015, FPR-016, FPR-020, FPR-021, FPR-022, FPR-030 to FPR-042, FPR-050, FPR-051, FPR-060 to FPR-063

The request carries every pre-resolved string the renderer places — translated labels, formatted dates, formatted currency values, and per-correction joined row strings: the backend does no translation, no formatting and no database lookup (FPR-013, FPR-021).

Renders the report, writes it to the platform Downloads directory under the caller-supplied leaf filename, then launches the system default PDF viewer on the saved file. Returns the absolute path the file was written to so the frontend can surface its final name in the confirmation toast.

`filename` is treated as a leaf name only — no path separators, no `..` segments, must end in `.pdf`, length-capped (200 chars). The destination directory is fixed to the platform Downloads folder; no user-supplied path component reaches the filesystem. If a same-named file already exists, a ` (N)` suffix is appended before the extension (`name.pdf` → `name (1).pdf` → …) so a re-export never silently overwrites a prior file.

- **Args:** `request: ReportGenerationRequest, filename: String`
- **Returns:** `String` — absolute path of the saved file
- **Errors:**
  - `InvalidRequest` — payload is structurally invalid: a required string is empty, exceeds the length cap, contains control characters, or a collection (header lines, unreconciled rows, correction groups, correction rows) exceeds its DoS-guard cap, or Section 3 or Section 4 holds no row or more than 1,000 (FPR-050, FPR-051, FPR-060 to FPR-063); or filename rejected by the leaf-name validator
  - `PdfGenerationFailed` — rendering failed downstream of validation (e.g. font load, internal renderer error)
  - `WriteFailed` — filesystem write failed (permission, disk full, missing Downloads dir, …)
  - `OpenFailed` — saved file could not be handed to the system PDF launcher (no associated app, launcher refused)

---

## Shared Types

`FundPaymentGroup` and `FundInvalidReason` are defined in `fund-contract.md`, `ProcedureStatus` in `procedure-orchestration-contract.md`.

```rust
// R2, R28 — structured parse result from a PDF statement
struct PdfParseResult {
    groups: Vec<PdfProcedureGroup>,
    unparsed_line_count: u32,
    unparsed_lines: Vec<String>,   // FPA-030 (R28) — up to five, as samples
}

struct PdfProcedureGroup {
    fund_label: String,        // the total line's fund name when not read (FPA-074)
    fund_full_name: String,
    payment_date: String,      // ISO date YYYY-MM-DD
    total_amount: i64,
    is_read: bool,             // FPA-073 — every line's fund and patient told apart, and one fund for all
    is_total_valid: bool,      // FPA-020 (R2) — true when the total is not compared (FPA-073)
    lines_total: i64,          // FPA-020 — the sum of its lines' amounts
    lines: Vec<NormalizedPdfLine>,
}

struct NormalizedPdfLine {
    line_index: u32,           // R20 — used for display ordering
    payment_date: String,
    // SSN, patient name, amount, start/end dates — required by matching algorithm
}

enum ReconciliationMatch {
    PerfectSingleMatch { pdf_line: NormalizedPdfLine, db_match: DbMatch },
    PerfectGroupMatch  { pdf_line: NormalizedPdfLine, db_matches: Vec<DbMatch> },
    SingleMatchIssue   { pdf_line: NormalizedPdfLine, db_match: DbMatch },
    GroupMatchIssue    { pdf_line: NormalizedPdfLine, db_matches: Vec<DbMatch> },
    TooManyMatchIssue  { pdf_line: NormalizedPdfLine, candidate_ids: Vec<String> },
    NotFoundIssue      { pdf_line: NormalizedPdfLine, nearby_candidates: Vec<NotFoundCandidate>,
                         refund_sources: LineRefundSources },
}

enum AnomalyType {
    FundMismatch,
    AmountMismatch,
    DateMismatch,
}

struct DbMatch {
    procedure_id: String,
    procedure_date: String,
    fund_id: Option<String>,
    amount: Option<i64>,
    anomalies: Vec<AnomalyType>,
}

struct NotFoundCandidate {
    procedure_id: String,
    patient_name: String,
    ssn: String,
    procedure_date: String,
    amount: i64,
}

// REF-251, REF-252 — what a negative line may take back; both lists empty for any other line
struct LineRefundSources {
    exact: Vec<LineRefundSource>,
    nearby: Vec<LineRefundSource>,
}

struct LineRefundSource {
    procedure_id: String,
    patient_name: Option<String>,
    ssn: Option<String>,
    procedure_date: String,
    received_amount: i64,            // REF-020
    payment_status: ProcedureStatus,
    gap: i64,                        // REF-252 — beyond the line's amount; negative when less
    has_other_ssn: bool,             // FPA-244
}

enum AutoCorrection {
    AmountMismatch  { procedure_id: String, pdf_amount: i64 },
    FundMismatch    { procedure_id: String, pdf_fund_label: String },
    DateMismatch    { procedure_id: String, pdf_date: String },
    CreateProcedure { ssn: String, patient_name: String, procedure_date: String,
                      payment_date: String, billed_amount: i64, pdf_fund_label: String },
    LinkProcedure   { procedure_id: String, pdf_ssn: String,
                      pdf_fund_label: String, payment_date: String },
    LinkRefund      { line: NormalizedPdfLine, source_procedure_id: String }, // FPA-241
    DisputeAmount   { procedure_id: String, paid_amount: i64 },
    SplitIntoProcedures { line: NormalizedPdfLine, parts: Vec<SplitPart> }, // FPA-257
}

// FPA-255 to FPA-258 — one part of a split line
struct SplitPart {
    procedure_date: String,       // as typed, YYYY-MM-DD or empty
    billed_amount: Option<i64>,   // thousandths of a euro
}

enum SplitInvalidReason { NoPart, TotalMismatch }           // FPA-255
enum SplitPartInvalidReason {                                // FPA-256
    DateEmpty, DateInvalid, DateOutOfRange, AmountEmpty, AmountWrongSign,
}

struct FundPaymentGroupCandidate {
    fund_label: String,
    payment_date: String,
    total_amount: i64,
    procedure_ids: Vec<String>,
    matched_amount: i64,
    is_fully_covered: bool,
}

struct ReconcileAndCandidatesResponse {
    candidates: Vec<FundPaymentGroupCandidate>,
    reconciliation: ReconciliationResult,
    issue_count: u32,              // matches that wait for the user (every *Issue)
    blocking_issue_count: u32,     // FPA-410 — of which TooManyMatchIssue, which no correction resolves
    pdf_date_range: Option<PdfDateRange>, // FPA-500 — null when no group has a line
    already_imported: bool,        // FPA-050, FPA-054 — nothing else is left to reconcile, unread_groups empty
    already_imported_groups: Vec<AlreadyImportedPdfGroup>, // FPA-051 — in PDF order
    left_out_groups: Vec<LeftOutPdfGroup>, // FPA-070 — left out of the import, in PDF order
    unread_groups: Vec<UnreadPdfGroup>, // FPA-074 — could not be read, in PDF order
}

// FPA-053, FPA-070, FPA-074 — first and last procedure dates of the PDF, both included, the lines
// of a group already imported, left out or not read counted
struct PdfDateRange {
    start: String, // ISO date YYYY-MM-DD
    end: String,
}

// FPA-051 — a PDF group already imported: a recorded group has its fund, date and total
struct AlreadyImportedPdfGroup {
    fund_label: String,
    payment_date: String,      // ISO date YYYY-MM-DD
    total_amount: i64,
}

// FPA-070 — a PDF group left out of the import: its stated total is zero or negative
struct LeftOutPdfGroup {
    fund_label: String,       // the total line's fund name when not read (FPA-077)
    payment_date: String,     // ISO date YYYY-MM-DD
    total_amount: i64,
}

// FPA-074 — a PDF group that could not be read (FPA-073), to be entered by hand
struct UnreadPdfGroup {
    fund_label: String,       // the total line's fund name
    payment_date: String,     // ISO date YYYY-MM-DD
    total_amount: i64,
}

struct ReconciliationResult {
    matches: Vec<ReconciliationMatch>,
}

struct UnreconciledProcedure {
    procedure_id: String,
    patient_name: String,
    ssn: String,
    procedure_date: String,
    amount: i64,
}

// FPR-011, FPR-013, FPR-021 — payload assembled by the frontend when the
// user clicks Report. Every string is pre-resolved (translated, formatted)
// before sending; the backend has no language tables and no formatters —
// it is a pure data → PDF assembler.
struct ReportGenerationRequest {
    title: String,                            // FPR-020 — pre-translated bold title
    continuation_title: String,               // FPR-022 — breadcrumb on pages 2+
    header_lines: Vec<String>,                // FPR-020 — pre-formatted info lines
    unreconciled: UnreconciledSection,        // FPR-030 to FPR-033
    correction_section_heading: String,       // FPR-040 — only used if groups non-empty
    correction_groups: Vec<CorrectionGroup>,  // FPR-040 to FPR-042 — empty list omits the section
    left_out_section: Option<NoteSection>,         // FPR-050, FPR-051 — None omits Section 3
    reading_warnings_section: Option<NoteSection>, // FPR-060 to FPR-063 — None omits Section 4
    page_label: String,                       // FPR-022 — e.g. "Page"
}

// FPR-050, FPR-060 — a section of pre-formatted rows under a heading, then a note.
// Section 3: each group the import left out (FPA-070), "fund | payment date | stated total".
// Section 4: when a group could not be read (FPA-074), a row giving their number and one per
// group: fund, payment date, stated total; then one pre-formatted row per group whose total does not match (FPA-020): fund, payment
// date, stated total, sum of lines; then, when a line was not read, a row giving their number and
// up to five of them (FPA-030), each cut by the frontend to 90 characters, a report line's width, control characters
// made spaces.
struct NoteSection {
    heading: String,
    note: String,       // Section 3: to note by hand; Section 4: to check on the statement
    rows: Vec<String>,  // at least one
}

// FPR-030 to FPR-033 — Section 1 content branches. The frontend chooses
// the variant based on whether any unreconciled procedures exist.
enum UnreconciledSection {
    // FPR-032 — empty-state confirmation; no table, no total
    Empty {
        heading: String,
        empty_message: String,
    },
    // FPR-031, FPR-033 — populated table with header row, data rows, total
    Rows {
        heading: String,
        column_headers: UnreconciledColumns,
        rows: Vec<UnreconciledRow>,
        total_label: String,                  // FPR-033 — translated "Total"
        total_value: String,                  // FPR-033 — pre-formatted currency
    },
}

// FPR-031 — column-header strings for the four-column unreconciled table.
// Frontend supplies translations; backend places them at fixed anchors.
struct UnreconciledColumns {
    date: String,
    patient: String,
    ssn: String,
    amount: String,
}

// FPR-031 — one data row of the unreconciled table. All four cells are
// pre-formatted by the frontend (date string, patient name, SSN, currency).
struct UnreconciledRow {
    date: String,
    patient: String,
    ssn: String,
    amount: String,
}

// FPR-041, FPR-042 — one correction group within Section 2.
// Frontend joins each correction's variant-specific columns into a single
// pre-formatted row string before sending; backend renders rows as opaque
// text lines beneath the group title.
struct CorrectionGroup {
    title: String,        // pre-translated, e.g. "Corrections de montant"
    rows: Vec<String>,    // each row is a pre-joined line
}
```

## Events

| Event                     | Trigger                                                                                                                                                                                    |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `ProcedureUpdated`        | After `create_fund_payment_with_auto_corrections` — procedures move to `Reconciled` / `PartiallyReconciled`, a linked line's to `OverpaymentRefund` and its source to `Overpaid` (FPA-241) |
| `FundPaymentGroupUpdated` | After `create_fund_payment_with_auto_corrections`                                                                                                                                          |
| `FundUpdated`             | After the same command, when it created a fund (R17)                                                                                                                                       |
| `PatientUpdated`          | After the same command, when it created or changed a patient                                                                                                                               |

## Changelog

- 2026-05-02 — Added by `fund-payment-auto-match` spec + retroactive from specta_builder.rs: extract_pdf_text, extract_pdf_text_from_bytes, parse_pdf_text, reconcile_pdf_procedures, reconcile_and_create_candidates, create_fund_payment_from_candidates, create_fund_payment_with_auto_corrections, get_unreconciled_procedures_in_range, get_fund_payment_group_edit_data
- 2026-05-06 — Added by `fund-payment-report` spec: generate_fund_reconciliation_report_pdf, EnrichedAutoCorrection
- 2026-05-07 — PR 2 implementation: `unreconciled_procedures` field type changed from `Vec<UnreconciledProcedure>` to `Vec<UnreconciledProcedureRow>` to remove the cross-use-case dependency flagged by reviewer-arch (B18). Field shape is preserved 1:1 for serde compatibility.
- 2026-05-07 — PR 2 i18n pivot: `ReportGenerationRequest` reshaped to carry pre-resolved strings only. Removed `locale`, `source_pdf_filename`, `period_start`, `period_end`, `generation_date`, `unreconciled_procedures`, `enriched_corrections`, `UnreconciledProcedureRow`, `EnrichedAutoCorrection`. Added `title`, `continuation_title`, `header_lines`, `unreconciled` (`UnreconciledSection` enum with `Empty` / `Rows` variants), `UnreconciledColumns`, `UnreconciledRow`, `correction_section_heading`, `correction_groups` (`CorrectionGroup` with pre-joined row strings), `page_label`. Backend is now a pure assembler with no translation or formatting logic; frontend resolves everything via i18next + `Intl.*` before invoking. Supersedes ADR-006.
- 2026-05-13 — Removed `save_fund_reconciliation_report_pdf`. Added `export_and_open_fund_reconciliation_report_pdf`: single command that renders, writes to the platform Downloads directory under a frontend-built locale-aware filename, and launches the system PDF viewer. Filename is validated as a leaf name; collisions use ` (N)` suffixing. Returns the absolute saved path. New error variant: `OpenFailed`.
- 2026-05-16 — Removed `export_reconciliation_csv` and its `CsvExportFailed` error. The CSV export was never wired to a frontend caller and was superseded by `generate_fund_reconciliation_report_pdf` / `export_and_open_fund_reconciliation_report_pdf` (PDF report, ADR-006). Dead code cleanup.
- 2026-10-10 — Modified by `fund-payment-auto-match` spec (FPA-060, FPA-065): extract_pdf_text gains `PdfHasNoText` (and lists `PdfPathRejected`, which it already returned); reconcile_and_create_candidates and reconcile_pdf_procedures gain `PdfHasNoLine` (and list `DatabaseError`, which they already returned). Removed `extract_pdf_text_from_bytes`: no such command is registered.
- 2026-10-10 — Modified by `fund-payment-auto-match` spec (FPA-070, FPA-072, FPA-075): reconcile_and_create_candidates returns `left_out_groups` (new type `LeftOutPdfGroup`); create_fund_payment_from_candidates and create_fund_payment_with_auto_corrections list `TotalAmountNotPositive`, now answered before any write
- 2026-10-18 — Modified by `fund-payment-auto-match` spec (TODO-008): added `check_split_into_procedures`; `create_fund_payment_with_auto_corrections` takes `SplitIntoProcedures` and answers `SplitInvalid` (FPA-255 to FPA-258)
- 2026-10-18 — Modified by `fund-payment-auto-match` spec (FPA-211, ticket #392): `create_fund_payment_with_auto_corrections` answers `DisputedAmountCorrected`
- 2026-10-25 — Modified by `fund-payment-auto-match` spec (FPA-212, ticket #424): `create_fund_payment_with_auto_corrections` answers `DisputedAmountOutOfRange`; it and `create_fund_payment_from_candidates` list `DatabaseError` (FPA-076), which they already returned
- 2026-10-25 — Ticket #423: the correction variant `AutoCorrection::ContestAmount` is renamed `DisputeAmount` (the glossary's word); same fields, the frontend sends the new tag.
- 2026-11-08 — Modified by `fund-payment-report` spec: `ReportGenerationRequest` gains `left_out_section: Option<LeftOutSection>` (FPR-050, FPR-051, #595): the groups left out for a total that is not positive, listed as Section 3.
- 2026-11-22 — Modified by `fund-payment-report` spec: `ReportGenerationRequest` gains `reading_warnings_section: Option<NoteSection>` (FPR-060 to FPR-062, #662); `LeftOutSection` is renamed `NoteSection`, which both sections use. `PdfProcedureGroup` gains `lines_total` (FPA-020), the sum the warnings show.
- 2026-12-12 — #597: `get_unreconciled_procedures_in_range` leaves out a written-off procedure (FPA-500, PRO-340); no signature change.
- 2026-12-13 — #600, FPA-160, FPA-241 to FPA-244: `NotFoundIssue` carries `refund_sources`; `LinkRefund` correction and its four refusals.
- 2026-12-13 — #908, FPA-041, FPA-050 to FPA-052: reconcile_and_create_candidates returns `already_imported_groups` (new type `AlreadyImportedPdfGroup`) and matches a negative line to its waiting procedure; `PaymentAlreadyImported` replaces `DuplicatePdf` and `LinkedLineInNoGroup`.
- 2026-12-13 — #871: removed `reconcile_pdf_procedures`, `create_fund_payment_from_candidates` (with its error `NoValidCandidates`) and `generate_fund_reconciliation_report_pdf`, which nothing called; `export_and_open_fund_reconciliation_report_pdf` renders the report. Removed the types `FundPaymentCandidateValidation` and `FundPaymentValidationStatus`, which no command used; `parse_pdf_text` lists no error, as it answers none.
- 2026-12-13 — #378: `create_fund_payment_with_auto_corrections` answers `ProcedureNotFound` for a candidate's or a `LinkProcedure`'s procedure that was deleted, which it answered as `DatabaseError`; no signature change.
- 2026-12-18 — #925: records what #908 changed in the errors of `create_fund_payment_with_auto_corrections`: `ProcedureAlreadyLinked` and `FundResolutionFailed` removed, `NoValidCandidatesAfterCorrections` listed (it was already returned); no signature change.
- 2026-12-19 — #548: `get_fund_payment_group_edit_data` takes no `fund_id`: it offers the group's own fund's procedures (FPM-110); its errors listed as sent: `PaymentGroupNotFound`, `DatabaseError` (it never sent `GroupNotFound` or `GroupLocked`).
- 2026-12-19 — #857: `create_fund_payment_with_auto_corrections` cites PRO-342A, PRO-343 and PRO-343B, the write-off it clears or keeps; no signature change.
- 2026-12-23 — #430: `reconcile_and_create_candidates` answers `issue_count`, `blocking_issue_count` and `pdf_date_range`, which the screen worked out.
- 2026-12-24 — #1028, FPA-032 to FPA-034, FPA-054, FPA-072 to FPA-074, FPA-077, FPR-063: `reconcile_and_create_candidates` returns `unread_groups` (new type `UnreadPdfGroup`) and `PdfProcedureGroup` gains `is_read`; Section 4 of the report lists the unread groups first; `create_fund_payment_with_auto_corrections` lists `NameEmpty`, `InvalidSsn`, `FundInvalid` and `LineProcedureIdEmpty`, which it already returned.
- 2026-12-24 — #368: `get_fund_payment_group_edit_data` and `FundPaymentGroupEditData` moved to `fund-contract.md`, with the other commands of a fund payment; `Reconciliated` corrected to `Reconciled`, as the wire sends `RECONCILED`; the three other events are listed; no signature change.
- 2026-12-24 — #1039, FPA-055 to FPA-057, FPA-110, FPA-260: a label finds its fund whatever its case and accents, under any of its spellings; no signature change.
