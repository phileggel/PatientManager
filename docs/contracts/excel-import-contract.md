# Contract — Excel Import

> Domain: excel-import
> Last updated by: #1068, 2026-12-25

## Commands

### `parse_excel_file` — R1, R2, R3, R4, R5, R6, EXI-011, EXI-012, EXI-013, EXI-014, EXI-014A, EXI-020A, EXI-020B, EXI-021, EXI-030A, EXI-030B, EXI-030C, EXI-031, EXI-032, EXI-080, EXI-090

Parses the Excel file at the given path, which must be an existing `.xlsx` file under the user's home directory. Reads `Patiente`, `Secu`, and monthly sheets. Assigns `temp_id` UUIDs to each entity (R5) and groups procedures by amount to derive `procedure_type_tmp_id` (R6). Validates SSNs (R3; EXI-030A–C) and fund identifiers (R4). A monthly row finds its patient by its `CODE` and its name, compared trimmed at its ends and lowercased (EXI-031, EXI-032, EXI-080). It finds its fund by the `Secu` identifier spelled as the row spells it, else by the first that holds the same words, case and accents ignored (EXI-090). Returns skipped lines and missing sheets in `parsing_issues` (R2, R21), each line once under the first cause of EXI-020A's order. On a monthly row, a patient name empty, whitespace only or an Excel error other than `#N/A` is `MissingPatientName`; on the `Patiente` sheet, an empty, whitespace-only or Excel-error name other than `#N/A` is too (EXI-020B). An `#N/A` name or an empty row is never reported (EXI-220). A text date is read only with its year in four digits (EXI-021): otherwise a row's `procedure_date` is `UnrecognizedDateFormat`, and its `confirmed_payment_date` stays as typed. Each parse draws new `procedure_type_tmp_id` UUIDs, so a type mapping holds for the parse that produced it only (EXI-070).

- **Args:** `file_path: String`
- **Returns:** `ParseExcelResponse`
- **Errors:** `PathRejected` (missing, outside the home directory, inside the app's data or log folder, wrong extension or not a regular file, or the home directory itself cannot be found), `InvalidFormat` (unreadable as xlsx, above 50 MB, above 1 GB once decompressed (EXI-011), or whose sheets the import reads show more than 100 MB of text together (EXI-013)), `SheetTooLarge { sheet, last_cell }` (a sheet the import reads spans more than 20 million cells; its name as the workbook spells it, and the cell where it ends, as `XFD1048576` (EXI-012)), `SheetUnreadable { sheet }` (the workbook lists a sheet the import reads, but its cells cannot all be read; its name as the workbook spells it (EXI-014); when several sheets are too large or unreadable, the first in the workbook's order is named, and one that is both is unreadable (EXI-014A)), `ParseError` (the reading crashed before its end)

---

### `read_excel_amounts_to_map` — EXI-110, EXI-231, EXI-250, EXI-252

The distinct amounts of the selected sheets, by sheet in month order, then by row: what the user maps to a procedure type before the import. An amount only another sheet holds is left out, since its rows are not imported (EXI-110). Each comes with its proposed type: the one of its saved mapping, unless that type is deleted (EXI-250), else the reserved type (EXI-252). Saved mappings that cannot be read are no error: the answer says so, and that import then calls `save_excel_amount_mappings` for none (EXI-231). Read-only.

- **Args:** `parsed_data: ParseExcelResponse, selected_sheets: Vec<String>` — as for `execute_excel_import`.
- **Returns:** `AmountsToMap`
- **Errors:** none — a failed read of the saved mappings is answered by `saved_mappings_read`.

---

### `execute_excel_import` — R8, R9, R10, R15, R16, R17, R18, R19, R20, R25, PRO-300, EXI-021, EXI-110, EXI-130, EXI-131, EXI-151, EXI-161, EXI-162, EXI-163, EXI-164, EXI-165, EXI-166, EXI-167, EXI-171, EXI-172, EXI-175, EXI-176, EXI-177, EXI-178, EXI-179, EXI-210, EXI-211, EXI-220, EXI-240, EXI-270, EXI-280, EXI-281, EXI-282, EXI-290

Executes the import from a previously parsed response. Resolves and creates patients (R8) and funds (R9: a fund already recorded, or created by an earlier row, is recognised whatever its case and accents, EXI-090). Selection is by sheet (EXI-270): the backend filters rows by `ExcelProcedure.sheet_month` equality against `selected_sheets`. For each selected sheet, checks blocking (R15) on the sheet's nominal month — in the workbook's year, the one the greatest number of the parsed rows are dated in, selected or not, the latest on a tie (EXI-282): a blocking status, a procedure a fund payment line, a bank entry or a procedure refund names (EXI-161), or a written-off one (EXI-162) — and lists the non-blocked months to replace (R16), those no row was accepted for excepted (EXI-172); under EXI-171 no month is blocked or replaced; their procedures are deleted before any procedure is created, in one transaction with every other write (EXI-175). Before any write, a mapping naming a type that does not exist (deleted since, or never created) refuses the import, whatever rows use it (EXI-151). For each procedure row in a selected sheet, the orchestrator applies the execute-time validation gates before creation: `procedure_date` and `confirmed_payment_date` must parse (EXI-280), their year in four digits (EXI-021), and `procedure_date` must fall in the sheet's nominal month of the workbook's year (EXI-281). Rows of a blocked month, then rows whose patient is not resolved, then those whose amount has no mapping, then those that fail a gate are added — one entry each, the first cause in that order — to `ImportExecutionResult.skipped_rows` (EXI-290) with the source sheet, row number, and a typed reason (`SkipReason`); the import continues with the remaining rows. Accepted procedures are created in the correct initial status (R19) and patient tracking fields are updated (R18). Procedures whose `procedure_type_tmp_id` is absent from `procedure_type_mapping` are skipped and reported (R25); one mapped to `imported-from-excel` is created with the reserved `import-pdf` type (EXI-131). Returns a detailed result report (R20).

> EXI-070: `parsed_data` and `procedure_type_mapping` come from the same parse.

- **Args:** `parsed_data: ParseExcelResponse, procedure_type_mapping: Map<String, String>, selected_sheets: Vec<String>` — `selected_sheets` carries canonical sheet names (`"Jan"`, `"Fév"`, …) matching `ExcelProcedure.sheet_month`.
- **Returns:** `ImportExecutionResult`
- **Errors:** `ProcedureTypeNotFound { procedure_type_id }` — the mapping names a type that does not exist, deleted since or never created, whatever rows use it; the default type `imported-from-excel` is never refused (EXI-151); `PatientInvalid`, `FundInvalid` — the domain refused a patient or fund of the workbook (EXI-179); `ImportFailed` — catch-all, a read or a write failed. A skipped row is counted in `procedures_skipped`; one of a selected sheet also gets a `skipped_rows` entry (EXI-290). On any of them nothing was written (EXI-175). A blocked month, a month with no accepted row or a skipped row is no failure (EXI-176).

---

### `save_excel_amount_mappings` — EXI-230, EXI-231

Persists the user's amount → procedure type choices, one per `amount`, a later save replacing it. Called when the user confirms the mapping step, unless `read_excel_amounts_to_map` could not read the saved ones (EXI-231).

- **Args:** `mappings: Vec<SaveExcelAmountMappingRequest>`
- **Returns:** `()`
- **Errors:** `DatabaseError` — infrastructure-only; no domain rejection.

---

## Shared Types

```rust
// R1, R6 — full parse result; its type mapping holds for it only (EXI-070)
struct ParseExcelResponse {
    patients: Vec<ExcelPatient>,
    funds: Vec<ExcelFund>,
    procedures: Vec<ExcelProcedure>,
    sheets: Vec<String>,             // the sheets with a row to import, in month order: what the user selects from (EXI-270)
    total_records: u32,
    parsing_issues: ParsingIssues,   // R2, R21 — skipped rows + missing sheets
}

struct AmountToMap {
    procedure_type_tmp_id: String,   // the key of the import's `procedure_type_mapping`
    amount: i64,                     // in thousandths of a euro
    proposed_type_id: String,        // EXI-252 — the saved type, which may be the default type "imported-from-excel" (EXI-250), else the reserved type "import-pdf"
}

struct AmountsToMap {
    amounts: Vec<AmountToMap>,
    saved_mappings_read: bool,       // EXI-231 — when false, the import saves no mapping
}

struct ExcelPatient {
    temp_id: String,          // R5 — UUID assigned at parse time
    name: String,
    ssn: String,              // may be empty or invalid; see R3
    latest_fund: Option<String>,  // col D, read-only — not persisted at import
}

struct ExcelFund {
    temp_id: String,
    fund_identifier: String,
    fund_name: String,
    fund_address: Option<String>,  // not persisted
}

// R6 — one procedure row from a monthly sheet
struct ExcelProcedure {
    patient_temp_id: String,
    fund_temp_id: Option<String>,
    procedure_type_tmp_id: String,    // UUID shared across all procedures with the same amount
    amount: i64,                      // in thousandths of a euro
    procedure_date: String,           // YYYY-MM-DD
    sheet_month: String,              // canonical sheet name e.g. "Jan" (EXI-270 — selection key)
    payment_method: Option<String>,   // raw column T value
    confirmed_payment_date: Option<String>,  // YYYY-MM-DD, or as typed when the parse could not read it (EXI-021)
    paid_amount: Option<i64>,
    awaited_amount: Option<i64>,      // ignored at execution (R17)
    source_row: u32,                  // EXI-290 — 1-based row index in the source sheet; transport metadata per IFC-026
}

struct ParsingIssues {
    skipped_rows: Vec<SkippedRow>,   // R2 — lines rejected during parsing
    missing_sheets: Vec<String>,     // EXI-220 — the monthly sheets the workbook does not list; never `Patiente` nor `Secu`
}

// On the wire: { "code": "<Variant>", ...params } (EXI-020, EXI-040, EXI-290).
enum SkipReason {
    InsufficientColumns {
        needed: u32,
    },
    MissingPatientName,         // EXI-020A — empty, whitespace only, or an Excel error other than `#N/A`
    MissingFundIdentifier,
    MissingFundName,
    UnrecognizedDateFormat {
        value: String,
    },
    MissingDate,                // EXI-020 — the date cell is empty
    PatientNotFound {
        name: String,           // the row's name, trimmed at its ends (EXI-080)
    },
    FundNotFound {
        identifier: String,
    },
    InvalidAmount {
        value: String,
    },
    InvalidProcedureDate {
        value: String,
    },
    InvalidConfirmedPaymentDate {
        value: String,
    },
    UnknownSheetName,
    DateOutsideSheetMonth {
        date: String,
    },
    UnmappedAmount {            // EXI-150 — no type mapped for this amount
        amount: i64,
    },
    MonthBlocked {              // EXI-160 — the row's month is blocked (YYYY-MM)
        month: String,
    },
    PatientNotResolved,         // EXI-290 — the row's patient matches none of the parse's
}

struct SkippedRow {
    sheet: String,
    row_number: u32,
    reason: SkipReason,
}

enum RefusedSheetReason {
    MonthBlocked,               // EXI-160, EXI-161, EXI-162
    NoAcceptedRow,              // EXI-172, EXI-171 included — only when the month is not blocked; EXI-211 — always, the month blocked or not
}

struct RefusedSheet {
    sheet: String,              // canonical sheet name, as in `ExcelProcedure.sheet_month`
    reason: RefusedSheetReason,
}

// EXI-163 — a month the import left as it was, with every procedure that blocks it
struct BlockedMonth {
    sheet: String,              // canonical sheet name
    month: String,              // YYYY-MM
    procedures: Vec<BlockingProcedure>, // by date, patient name (none last), then amount
}

struct BlockingProcedure {
    procedure_id: String,
    procedure_date: String,     // YYYY-MM-DD
    patient_name: Option<String>,
    billed_amount: i64,         // in thousandths of a euro
    payment_status: ProcedureStatus, // procedure-orchestration-contract.md
    holds: Vec<ProcedureHold>,  // EXI-164 — in the order to undo them; empty when its status alone blocks
}

// EXI-164 — on the wire: { "kind": "<Variant>", ...params }; every date YYYY-MM-DD, every amount in thousandths of a euro
enum ProcedureHold {
    OtherRefund {               // EXI-166 — another procedure's refund that keeps the payment; the earliest first
        date: String,
        amount: i64,            // negative: the refund procedure's amount
        patient_name: Option<String>,
    },
    Refund {                    // its own; alone for the procedure a refund created (EXI-165)
        date: String,
        amount: i64,            // negative: the refund procedure's amount
    },
    WriteOff {
        date: String,
    },
    BankEntry {                 // pays it, or settles its payment
        date: String,
        amount: i64,
        entry_type: BankEntryType, // bank-contract.md
    },
    FundPayment {
        date: String,
        amount: i64,
        fund_name: Option<String>,
        other_month_procedures: u32, // EXI-167
    },
}

// R20 — summary counters returned after execution
struct ImportExecutionResult {
    patients_created: u32,
    patients_reused: u32,
    funds_created: u32,
    funds_reused: u32,
    procedures_created: u32,
    procedures_skipped: u32,            // EXI-210 — execute-time skips only: unselected sheet; and, each also in skipped_rows, blocked month, unresolved patient, unmapped amount (R25), date gates (EXI-280/281)
    procedures_deleted: u32,
    months_imported: u32,               // EXI-210 — selected sheets whose month was imported
    refused_sheets: Vec<RefusedSheet>,  // EXI-210 — every other selected sheet, and those the parse skipped whole (EXI-211); in month order
    blocked_months: Vec<BlockedMonth>,  // EXI-220 — the selected sheets whose month is blocked, in month order; never a sheet of EXI-211, which cannot be selected
    missing_sheets: Vec<String>,        // EXI-220 — the parse's
    skipped_rows: Vec<SkippedRow>,      // EXI-220 — the parse's, and every skipped row of a selected sheet (EXI-290); by sheet in month order, then row; `Patiente` and `Secu` last
}

// EXI-230 — one amount → procedure type choice to save
struct SaveExcelAmountMappingRequest {
    amount: i64,
    procedure_type_id: String,
}
```

## Events

| Event              | Trigger (EXI-177)                                     |
| ------------------ | ----------------------------------------------------- |
| `ProcedureUpdated` | `execute_excel_import` deleted or created a procedure |
| `PatientUpdated`   | `execute_excel_import` wrote a patient                |
| `FundUpdated`      | `execute_excel_import` created a fund                 |

Each is raised after the commit, at most once per import; a failed import raises none.

## Changelog

- 2026-12-25 — #1068, EXI-021: a text date whose year is not written in four digits skips its row, at the parse for `procedure_date`, at the import for `confirmed_payment_date`. No signature, type or error change.
- 2026-12-25 — #1075, EXI-231, EXI-252: `read_excel_amounts_to_map` returns `AmountsToMap`, each amount with its proposed type; `get_excel_amount_mappings` and `ExcelAmountMapping`, which the mapping step proposed from, are removed.
- 2026-12-24 — #1039, EXI-090: a fund is recognised whatever its case and accents, in the `Secu` sheet and in a monthly row; no signature change.
- 2026-12-13 — #881: `ImportExecutionResult.blocked_months` names the procedures that block each month and what to undo on each (EXI-163 to EXI-167, EXI-220); `refused_sheets` lists a sheet the parse skipped whole (EXI-211).
- 2026-12-12 — #865: `ImportExecutionResult.blocked_months` replaced by `months_imported` and `refused_sheets` (EXI-210); `execute_excel_import` blocks a month holding a write-off (EXI-162), keeps a month no row was accepted for (EXI-172), and reads every month in the workbook's year (EXI-281, EXI-282).
- 2026-11-28 — #789: `parse_excel_file` matches a row's patient by its name, trimmed at its ends (EXI-031, EXI-080), and reports as `MissingPatientName` a whitespace-only name and an Excel-error name other than `#N/A`, on the monthly sheets (EXI-020A) and the `Patiente` sheet (EXI-020B). No signature or type change.
- 2026-11-28 — #751: `parse_excel_file` reads a `CODE` cell's SSN once every whitespace is removed (EXI-030), and a row whose valid SSN no patient holds finds a patient with no SSN by name (EXI-031, EXI-032). No signature or type change.
- 2026-11-21 — #706: `execute_excel_import` says the default type is never refused (EXI-151).
- 2026-11-15 — #621: `ProcedureTypeNotFound` (EXI-151); `SkipReason::MissingDate`, `UnmappedAmount`, `MonthBlocked`, `PatientNotResolved`; every skipped row of a selected sheet in `skipped_procedures`; EXI-161 blocks a month for a bank entry or a procedure refund too.
- 2026-11-14 — #647: the spec holds business rules only; EXI-070 says a mapping holds for its parse, EXI-110 and EXI-130 back `execute_excel_import`; EXI-220's merged, sorted report is assembled on screen today, owed by #429. No signature, type or error change.
- 2026-11-07 — `execute_excel_import` stores the default type `imported-from-excel` as the reserved `import-pdf` type (EXI-131).
- 2026-11-01 — `SkippedRow.reason` documented as the `SkipReason` the wire already carries (EXI-290); EXI-171's exception stated on `execute_excel_import`.
- 2026-05-02 — Added by `excel-import` spec: parse_excel_file, execute_excel_import, get_excel_amount_mappings, save_excel_amount_mappings
- 2026-05-25 — Updated by `excel-import` spec (EXI-270/280/281/290 + IFC-026):
  - `execute_excel_import`: arg `selected_months` → `selected_sheets` (canonical sheet names matching `sheet_month`)
  - `ExcelProcedure`: added `source_row: u32` (transport metadata for execute-time skip reporting)
  - `ImportExecutionResult`: added `skipped_procedures: Vec<SkippedRow>` (execute-time skip report, mirrors parse-time `parsing_issues.skipped_rows`)
- 2026-06-06 — Typed-error migration: all 4 commands return `ExcelImportError` (flat `#[serde(tag = "code")]` enum) instead of `Result<T, String>`. `get_excel_amount_mappings` / `save_excel_amount_mappings` now surface `DatabaseError` on infra failure (previously `Errors: —`).
- 2026-10-24 — `parse_excel_file`: a path inside the app's data or log folder is `PathRejected`, a file above 50 MB `InvalidFormat` (#512).
- 2026-11-01 — `execute_excel_import`: every write is one transaction, so on any error nothing was written (EXI-175, #580); its events are raised after the commit; `PatientInvalid` and `FundInvalid` added (EXI-179).
- 2026-12-22 — `parse_excel_file`: a workbook above 1 GB once decompressed is `InvalidFormat` (EXI-011, #547).
- 2026-12-23 — #964: `parse_excel_file` says that `ParseError` is never returned today, and that `PathRejected` covers a home directory that cannot be found. No signature, type or error change.
- 2026-12-23 — #955: `parse_excel_file` refuses a sheet spanning more than 20 million cells with the new `SheetTooLarge` (EXI-012), and more than 100 MB of text as `InvalidFormat` (EXI-013).
- 2026-12-23 — #963: `parse_excel_file` reads the workbook off the runtime threads, and returns `ParseError` when that reading crashes. No signature or type change.
- 2026-12-23 — #981: `parse_excel_file` refuses a workbook with an unreadable sheet with the new `SheetUnreadable` (EXI-014, EXI-014A), which `missing_sheets` or an empty list hid until then; `missing_sheets` says which sheets it lists.
- 2026-12-23 — #429: `read_excel_amounts_to_map` added; `ParseExcelResponse` gains `sheets`; `ImportExecutionResult` answers the whole report of EXI-220: `missing_sheets` added, `skipped_procedures` replaced by `skipped_rows`, merged with the parse's and sorted.
