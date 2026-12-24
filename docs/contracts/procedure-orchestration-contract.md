# Contract — Procedure Orchestration

> Domain: procedure-orchestration
> Backend module: use_cases/procedure_orchestration
> Last updated by: #1048, 2026-12-24

## Commands

### `read_all_procedures` — PRO-170, PRO-310

Returns all procedures, by procedure date ascending (PRO-170), those of one day in the order they were recorded, each with whether it is overdue (PRO-310), judged over all of them. The screen filters them by period, search and status.

- **Args:** —
- **Returns:** `Vec<ListedProcedure>`
- **Errors:** `DatabaseError`

---

### `get_procedure_statistics` — PRO-060, PRO-342

Returns the statistics of the procedures given, the ones the screen shows after its filters. An unknown id counts for nothing, one given twice counts once.

- **Args:** `ids: Vec<String>`
- **Returns:** `ProcedureStatistics` — all 0 for no id
- **Errors:** `DatabaseError`

---

### `get_unpaid_procedures` — PRO-330, PRO-331, PRO-332, PRO-333

Returns the unpaid procedures from one month to another (PRO-330), none written off, by procedure date ascending (PRO-170), each with its awaited amount (PRO-331) and whom it is awaited from (PRO-332), both derived.

- **Args:** `from_month: String, to_month: String` — each `YYYY-MM`
- **Returns:** `Vec<UnpaidProcedure>`
- **Errors:** `UnpaidPeriodInvalid` — a month that is not a valid `YYYY-MM` month, or a first month after the last (PRO-333); `DatabaseError`

---

### `add_procedure` — PRO-125, PRO-200, PRO-210, PRO-220, PRO-230, PRO-260, PRO-260A

Creates a new procedure. Validates mandatory fields, every missing or malformed one at once (PRO-125, PRO-200) and checks FK existence for `patient_id`, `procedure_type_id`, and optionally `fund_id` (PRO-210). `payment_method` is always `None` at creation via the frontend form (PRO-220). Initial status is always `Created` (PRO-230). Updates patient tracking fields if the new procedure is the most recent (PRO-260), written with the procedure: a failed update leaves no procedure (PRO-260A).

- **Args:** `patient_id: String, fund_id: Option<String>, procedure_type_id: String, procedure_date: String, billed_amount: Option<i64>` (`None`: the form's amount is empty or cannot be read, refused)
- **Returns:** `Procedure`
- **Errors:** `ProcedureInvalid { reasons: Vec<ProcedureInvalidReason> }` (nothing written), `PatientNotFound`, `ProcedureTypeNotFound`, `FundNotFound`, `DatabaseError` (nothing written, PRO-260A)

---

### `update_procedure` — PRO-125, PRO-190, PRO-250, PRO-251, PRO-252, PRO-255, PRO-256, PRO-342B, PRO-343, REF-170, REF-200, REF-261

Accepts all procedure fields without re-inference (PRO-250); PRO-190's and REF-200's refusals are not raised yet (#379): `ProcedureEditBlocked` names them. Refuses a missing patient, type, date or billed amount, or a malformed date, all at once (PRO-125); a billed amount of 0 is accepted. Values all equal to the stored procedure are answered `Unchanged` and nothing is written (PRO-255). Refusals in order (PRO-256): missing fields (PRO-125), an unknown procedure (PRO-252), a changed `patient_id`, `procedure_type_id` or `fund_id` that does not exist; a kept one stays valid (PRO-251). For procedures in `Overpaid` status, propagates any `procedure_type_id` change to the linked refund procedure atomically (REF-170). `written_off_on` is not taken from the edit: the stored write-off is kept while the edited procedure's status is one PRO-330 counts as unpaid and its awaited amount (PRO-331) is above 0, or while it is `Overpaid` (REF-261), and cleared otherwise (PRO-342B, PRO-343).

- **Args:** `raw: RawProcedure`
- **Returns:** `ProcedureEdit`
- **Errors:** `ProcedureInvalid { reasons: Vec<ProcedureInvalidReason> }` (nothing written), `PatientNotFound`, `ProcedureTypeNotFound`, `FundNotFound`, `ProcedureNotFound`, `ProcedureEditBlocked` (PRO-190, REF-200; not raised until #379); `DatabaseError`

---

### `delete_procedure` — PRO-030, PRO-030A–C, PRO-270, PRO-270A

Really deletes a procedure after checking it is not in a blocking status (PRO-030A — `Reconciled`, `PartiallyReconciled`, `FundPaid`, `PartiallyFundPaid`, `DirectlyPaid`, `Overpaid`, `OverpaymentRefund`) and that no fund payment line, bank entry or refund record refers to it (PRO-030B); an unknown one is refused (PRO-030C). Updates patient tracking fields after deletion (PRO-270), written with the deletion: a failed update leaves the procedure stored (PRO-270A).

- **Args:** `id: String`
- **Returns:** `()`
- **Errors:** `ProcedureNotFound`, `ProcedureDeleteBlocked` (a blocking status, or a record still referring to it), `DatabaseError` (nothing changed, PRO-270A)

---

### `write_off_procedure` — PRO-340, PRO-340A

Writes off a procedure's awaited amount: its `written_off_on` becomes today; its status, amounts and other fields do not change (PRO-340). Refused, nothing written, for an unknown procedure, one already written off, or one whose status is not unpaid or that awaits nothing (PRO-340A). Backend module: `context/procedure`.

- **Args:** `id: String`
- **Returns:** `Procedure`
- **Errors:** `ProcedureNotFound`, `ProcedureAlreadyWrittenOff`, `ProcedureAwaitsNothing` — a status PRO-330 does not count as unpaid, or an awaited amount of 0 (PRO-340A); `DatabaseError`

---

### `undo_procedure_write_off` — PRO-341, PRO-341A

Undoes a procedure's write-off: `written_off_on` is cleared (PRO-341). Refused, nothing written, for an unknown procedure or one not written off (PRO-341A). Backend module: `context/procedure`.

- **Args:** `id: String`
- **Returns:** `Procedure`
- **Errors:** `ProcedureNotFound`, `ProcedureNotWrittenOff` (PRO-341A); `DatabaseError`

---

### `get_written_off_procedures` — PRO-344

Returns the written-off procedures, whatever their date, by procedure date ascending (PRO-170). Backend module: `context/procedure`.

- **Args:** —
- **Returns:** `Vec<Procedure>`
- **Errors:** `DatabaseError`

---

### `read_yearly_metrics` — DSH-010 to DSH-014

Returns the dashboard's figures of every year that has a procedure or a confirmed payment, the latest first, in one read: the screen picks the year it shows and the one before. A procedure counts in the month of its `procedure_date`, with its billed amount; a payment in the month of its `confirmed_payment_date`, with its paid amount, unless none or 0 is paid. A negative amount lowers its month and counts neither as a procedure, nor as a payment, nor for its patient (DSH-014). A patient counts once a month and once a year. Backend module: `context/procedure`.

- **Args:** —
- **Returns:** `YearlyMetrics`
- **Errors:** `DatabaseError`

---

## Shared Types

```rust
// PRO-310 — a procedure of the list, with whether it is overdue.
struct ListedProcedure {
    procedure: Procedure,
    is_overdue: bool,
}

// PRO-060 — amounts in thousandths of a euro.
struct ProcedureStatistics {
    patient_count: u32,    // distinct patients
    procedure_count: u32,
    billed_total: i64,
    // A missing paid amount counts as the billed one in `Reconciled`, `FundPaid`,
    // `DirectlyPaid`, `ImportDirectlyPaid` and `ImportFundPaid`, else as 0: what the
    // screen did, open with the owner in #379.
    received_total: i64,
    // Billed minus received as above, never below 0 per procedure; 0 for a
    // written-off one (PRO-342).
    awaited_total: i64,
}

// PRO-330 to PRO-332 — an unpaid procedure, read with what is awaited and from whom.
struct UnpaidProcedure {
    procedure: Procedure,
    awaited_amount: i64,        // PRO-331, thousandths of a euro, above 0 (PRO-330)
    awaited_from: AwaitedFrom,  // PRO-332
}

enum AwaitedFrom {              // on the wire: { "kind": "Fund", "fund_id": … } | { "kind": "Patient" }
    Fund { fund_id: String },
    Patient,
}
```

```rust
struct Procedure {
    id: String,
    patient_id: String,
    fund_id: Option<String>,
    procedure_type_id: String,
    procedure_date: String,              // ISO date YYYY-MM-DD
    billed_amount: i64,                  // in thousandths of a euro
    payment_method: PaymentMethod,
    // Stage 1 — fund-declared payment date from the fund document;
    // set by fund-payment-* reconciliation flows when the procedure
    // enters a FundPaymentGroup (FPM-320, FPA-300), cleared on removal
    // (FPM-310, FPM-400).
    fund_reconciliation_date: Option<String>,
    // Stage 2 — bank-side confirmed payment date; set by
    // bank-statement-* reconciliation flows or directly at Excel
    // import (column J) for procedures arriving with payment data
    // already present.
    confirmed_payment_date: Option<String>,
    paid_amount: Option<i64>,
    payment_status: ProcedureStatus,
    // PRO-340 — the day its awaited amount was written off (ISO date
    // YYYY-MM-DD), if it was. Set only by `write_off_procedure`; cleared by
    // `undo_procedure_write_off` and by any command — an edit, a payment or
    // a payment's removal, in this contract or another — that leaves the
    // procedure in a status PRO-330 does not count as unpaid or awaiting
    // nothing (PRO-343); never set again by that command (PRO-343A).
    written_off_on: Option<String>,
}

// PRO-250 — raw update input from the frontend (no re-inference)
struct RawProcedure {
    id: String,
    patient_id: String,
    fund_id: Option<String>,
    procedure_type_id: String,
    procedure_date: String,              // as typed, YYYY-MM-DD or empty (PRO-125)
    billed_amount: Option<i64>,          // None: empty or not readable, refused (PRO-125)
    payment_method: Option<String>,      // raw string
    // Typed dates (YYYY-MM-DD): a malformed value is refused when the
    // command's arguments are read, before it runs; an edit sends them back as read (PRO-250).
    fund_reconciliation_date: Option<String>,
    confirmed_payment_date: Option<String>,
    paid_amount: Option<i64>,
    // As the screen read it; an unknown status is refused when the
    // command's arguments are read, before it runs (TODO-030).
    payment_status: ProcedureStatus,
}

// PRO-255 — what an edit from the form did; on the wire
// { outcome: "Updated", procedure } or { outcome: "Unchanged" }
enum ProcedureEdit {
    Updated { procedure: Procedure },
    Unchanged,                           // values equal the stored ones, nothing written
}

// PRO-125 — one per refused field, all answered at once
enum ProcedureInvalidReason {
    PatientIdEmpty,
    ProcedureTypeIdEmpty,
    ProcedureDateEmpty,
    ProcedureDateInvalid,
    BilledAmountEmpty,
}

enum ProcedureStatus {
    None,
    Created,
    Reconciled,
    PartiallyReconciled,
    FundPaid,
    PartiallyFundPaid,
    DirectlyPaid,
    ImportDirectlyPaid,
    ImportFundPaid,
    Overpaid,
    OverpaymentRefund,
}

enum PaymentMethod {
    None,
    Cash,
    Check,
    BankCard,
    BankTransfer,
}


// #426 — the dashboard's figures
struct YearlyMetrics {
    categories: Vec<Option<String>>, // of the procedure types, sorted; null for the types without one
    years: Vec<YearMetrics>,         // the latest first
}

struct YearMetrics {
    year: i32,
    procedures: MonthlyTable, // by procedure date, billed amounts
    payments: MonthlyTable,   // by confirmed payment date, paid amounts
}

struct MonthlyTable {
    patient_count: u32,        // distinct over the year
    procedure_count: u32,      // the sum of its months'
    amounts: Vec<i64>,         // per category, the sum of its months'
    total: i64,                // the sum of its months'
    months: Vec<MonthMetrics>, // twelve, January first
}

struct MonthMetrics {
    patient_count: u32, // distinct over the month
    procedure_count: u32,
    amounts: Vec<i64>,  // in thousandths of a euro, one per category, in the order of `categories`
    total: i64,         // the sum of its amounts
}
```

## Events

| Event              | Trigger                                                                          |
| ------------------ | -------------------------------------------------------------------------------- |
| `ProcedureUpdated` | After `add_procedure`, `update_procedure` answered `Updated`, `delete_procedure` |
| `ProcedureUpdated` | After `write_off_procedure`, `undo_procedure_write_off` (PRO-340, PRO-341)       |
| `PatientUpdated`   | After `add_procedure` moved tracking (PRO-260)                                   |
| `PatientUpdated`   | After `delete_procedure` (PRO-270)                                               |

A creation or deletion that fails raises neither (PRO-260A, PRO-270A).

## Changelog

- 2026-10-18 — Modified by `procedure-orchestration` spec (TODO-026): `add_procedure`, `update_procedure` (PRO-125, PRO-251, PRO-252, PRO-255, PRO-256)
- 2026-10-18 — Modified by `procedure-orchestration` spec (TODO-030): `update_procedure` — `RawProcedure.payment_status` typed `ProcedureStatus` (PRO-250)
- 2026-11-07 — `delete_procedure` (#588, PRO-030): a procedure is really deleted; one a payment record still refers to is refused with `ProcedureDeleteBlocked`. The error was misnamed `DeletionBlocked` here.
- 2026-11-08 — `delete_procedure`: `DatabaseError` listed again (release sweep).
- 2026-11-14 — #646: the spec holds business rules only; references follow (PRO-170, PRO-190, PRO-030A–C). No signature or type change.
- 2026-11-15 — #606: `PatientUpdated` after the tracking writes of `add_procedure` and `delete_procedure` (PRO-260, PRO-270).
- 2026-11-21 — #705: `add_procedure` and `delete_procedure` write the procedure and its patient's tracking together (PRO-260A, PRO-270A); `add_procedure` lists `DatabaseError`.
- 2026-11-22 — #720: `read_all_procedures` and `read_procedures_by_ids` list `DatabaseError`; `add_procedure`'s `fund_id` is optional, as the command takes it.
- 2026-11-29 — #494: `get_unpaid_procedures`, `UnpaidProcedure`, `AwaitedFrom`, the error `UnpaidPeriodInvalid` (PRO-330 to PRO-333).
- 2026-12-12 — #597: `write_off_procedure`, `undo_procedure_write_off`, `get_written_off_procedures`, `Procedure.written_off_on`, the errors `ProcedureAlreadyWrittenOff`, `ProcedureAwaitsNothing`, `ProcedureNotWrittenOff` (PRO-340 to PRO-344); `update_procedure` keeps the stored write-off while it holds (PRO-342B, PRO-343); `get_unpaid_procedures` leaves out a written-off procedure (PRO-330).
- 2026-12-12 — #858: an imported procedure paid in part (`ImportFundPaid`, `ImportDirectlyPaid`) counts as unpaid (PRO-330): `get_unpaid_procedures` returns it, `write_off_procedure` accepts it and `update_procedure` keeps its write-off. `update_procedure` and `get_unpaid_procedures_by_fund` list the errors the code raises. No signature or type change.
- 2026-12-19 — #927: `update_procedure` keeps the write-off of an `Overpaid` procedure (REF-261); no signature change.
- 2026-12-23 — #426: added `read_yearly_metrics` and its types; the dashboard computed them on screen from `read_all_procedures`.
- 2026-12-23 — #365: `get_unpaid_procedures_by_fund` is renamed `get_created_procedures_by_fund`, for what it answers; nothing else changes.
- 2026-12-24 — #1016: `read_yearly_metrics` answers the total of each month and, for each `MonthlyTable`, its `procedure_count`, `amounts` and `total`, in place of the `procedure_count` of `YearMetrics`; a negative amount is no longer counted, nor its patient (DSH-014).
- 2026-12-24 — #368: `get_created_procedures_by_fund` and `read_procedures_by_ids` moved to `fund-contract.md`, with the commands of a fund payment; no signature change.
- 2026-12-24 — #427: `read_all_procedures` answers `ListedProcedure`, in the order of PRO-170, in place of `Procedure`; `get_procedure_statistics` and `ProcedureStatistics` are new. The screen no longer computes either.
- 2026-12-24 — #1048: `add_procedure` and `RawProcedure` take a `billed_amount` that may be missing, refused as `BilledAmountEmpty` with the form's other fields (PRO-125).
