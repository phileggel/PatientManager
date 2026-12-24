# Contract — Fund

> Domain: fund
> Backend module: context/fund; `delete_fund`, `get_created_procedures_by_fund` and `read_procedures_by_ids` in use_cases/procedure_orchestration; the group commands in use_cases/fund_payment_manual_management
> Last updated by: #1039, 2026-12-24

## Commands

### Fund CRUD

### `add_fund`

Creates a new fund with an identifier and a name. Both are trimmed: the screen sends what was typed.

- **Args:** `fund_identifier: String, fund_name: String`
- **Returns:** `Fund`
- **Errors:** `FundInvalid { reasons }` (every empty field at once: `IdentifierEmpty`, `NameEmpty`), `IdentifierAlreadyUsed` (the identifier names a recorded fund, case, accents and spacing ignored: PRO-292A, FPA-055), `DatabaseError`

---

### `read_all_funds`

Returns all funds. Used to populate the fund dropdown in the procedure form and the fund filter in various pickers.

- **Args:** —
- **Returns:** `Vec<Fund>`
- **Errors:** `DatabaseError`

---

### `update_fund`

A user's edit of a fund: the identifier and the name, trimmed and validated, are written onto the stored fund.

- **Args:** `fund: Fund`
- **Returns:** `Fund`
- **Errors:** `FundInvalid { reasons }` (as `add_fund`), `FundNotFound`, `IdentifierAlreadyUsed` (the identifier names another recorded fund: PRO-292B; when the edited fund's own already did, only another fund's very spelling is refused: PRO-292C), `DatabaseError`

---

### `delete_fund` — PRO-290 to PRO-293

Deletes a fund (PRO-292); its identifier can be used again. Refuses a fund procedures or fund payment groups use, with both counts. An unknown id is not an error: the command succeeds and changes nothing. In the same transaction, every patient whose latest fund is this one has it cleared (PRO-290); a failure leaves both unchanged. Handled by the `procedure_orchestration` use case.

- **Args:** `id: String`
- **Returns:** `()`
- **Errors:** `FundInUse { procedure_count, payment_group_count }` (PRO-291), `DatabaseError`

---

### Fund Payment Group CRUD

### `read_all_fund_payment_groups` — FPM R10

Returns all fund-payment groups with their lines and derived `is_locked` state. `is_locked` follows the group's stored status (FPM R10).

- **Args:** —
- **Returns:** `Vec<FundPaymentGroup>`
- **Errors:** `DatabaseError`

---

### `get_created_procedures_by_fund` — FPM-100, FPM-110

Returns every procedure of the given fund in `Created` status, a written-off one or one billed at 0 included. Fills the picker of a new fund payment (FPM-110 — only procedures of the chosen fund are offered); an edit's come from `get_fund_payment_group_edit_data`. Handled by the `procedure_orchestration` use case.

- **Args:** `fund_id: String`
- **Returns:** `Vec<Procedure>` — empty for an unknown fund
- **Errors:** `DatabaseError`

---

### `read_procedures_by_ids`

Returns procedures by a list of IDs. Gives the fund payment list its procedures' details. Handled by the `procedure_orchestration` use case.

- **Args:** `ids: Vec<String>`
- **Returns:** `Vec<Procedure>`
- **Errors:** `DatabaseError`

---

### `get_fund_payment_group_edit_data` — FPM-100, FPM-110, FPM-550

Returns the two lists of the edit window: the procedures the group holds, whatever their status, and the ones it can add, the group's own fund's `Created` procedures (FPM-110) dated up to its payment date (FPM-550).

- **Args:** `group_id: String`
- **Returns:** `FundPaymentGroupEditData`
- **Errors:** `PaymentGroupNotFound { fund_payment_group_id }`, `DatabaseError`

---

### `create_fund_payment_group` — FPM-200, FPM-120, FPM-121, FPM-122, R4, R5, R8, PRO-342A, PRO-343, PRO-343B

Creates a fund-payment group with the given procedures. Refuses a missing or unknown fund, a missing or invalid payment date, an empty selection and a procedure the group cannot hold (unknown, not `Created`, of another fund or of none, or given twice: FPM-120), all at once, and writes nothing then (FPM-200); with no fund to compare, the procedures' fund is not judged (FPM-121); a procedure's date is not judged (FPM-122); a date with a one-digit month or day is stored as `YYYY-MM-DD`. The group and its procedures are written on one transaction (ADR-003). Computes `total_amount` as the sum of `billed_amount` of selected procedures (FPM R4). Each added procedure moves to `Reconciled`; `fund_reconciliation_date` is set to the group payment date; `paid_amount` is set to the procedure amount (FPM R8). A written-off procedure is held as any other (PRO-342A): paid in full it loses its write-off (PRO-343), left awaiting it keeps it (PRO-343B).

- **Args:** `fund_id: String, payment_date: String, procedure_ids: Vec<String>`
- **Returns:** `FundPaymentGroup`
- **Errors:** `FundPaymentGroupInvalid { reasons }` (FPM-200, FPM-120), `TotalAmountNotPositive` (the chosen procedures sum to zero or less), `DatabaseError`

---

### `update_fund_payment_group_with_procedures` — FPM-300A, FPM-300B, FPM-120, FPM-122, R4, R6, R7, R8, R9, REF-257

Updates the payment date and/or procedure composition of an existing group. Removed procedures revert to `Created` (FPM R7); added procedures move to `Reconciled` (FPM R8). Total recomputed (FPM R4). The date is read and stored as `create_fund_payment_group` says. Refuses an unknown group first; then a missing or invalid payment date, an empty selection and a procedure the group cannot hold (one it adds that is not `Created` or of another fund or of none, or one given twice or not found: FPM-120; a date is not judged, FPM-122), all at once (FPM-300A); then a group `BankPaid` (FPM R9, FPM-340), then a group that holds an `Overpaid` procedure or a refund's (REF-257). A date (in its stored form) and procedures (as a set, order aside) equal to the stored group's are answered `Unchanged`, decided after these refusals, before any write: nothing written, no event published (FPM-300B). The group and its procedures are written on one transaction (ADR-003).

- **Args:** `group_id: String, payment_date: String, procedure_ids: Vec<String>`
- **Returns:** `FundPaymentGroupEdit`
- **Errors:** `FundPaymentGroupInvalid { reasons }` (FPM-300A, FPM-120), `PaymentGroupNotFound { fund_payment_group_id }`, `GroupLocked`, `GroupHoldsRefund` (REF-257), `TotalAmountNotPositive` (the procedures sum to zero or less), `DatabaseError`

---

### `delete_fund_payment_group` — FPM R9, R11, REF-240, REF-257

Really deletes the group and its lines, and resets all linked procedures to `Created`, clearing their `fund_reconciliation_date` and `paid_amount`. Refuses, in this order, an unknown group, a refund's group (REF-240), a group `BankPaid` (FPM R9, FPM-340), then a group that holds an `Overpaid` procedure or a refund's (REF-257). The procedures, the lines and the group are written on one transaction (ADR-003). Also rejects deletion of a group whose `origin` is `Refund` (REF-240), whoever calls the use case.

- **Args:** `group_id: String`
- **Returns:** `()`
- **Errors:** `PaymentGroupNotFound { fund_payment_group_id }`, `GroupLocked`, `GroupHoldsRefund` (REF-257), `RefundGroupProtected` (REF-240), `DatabaseError`

---

## Shared Types

`Procedure` is defined in `procedure-orchestration-contract.md`.

```rust
struct Fund {
    id: String,
    fund_identifier: String,
    name: String,
    temp_id: Option<String>,   // batch import only; absent on the wire otherwise
}

// One per invalid field of a fund form, inside `FundInvalid { reasons }`
enum FundInvalidReason { IdentifierEmpty, NameEmpty }

// FPM-200, FPM-300A — one per refused field, inside `FundPaymentGroupInvalid { reasons }`;
// at most one of DateMissing / DateInvalid
enum FundPaymentGroupInvalidReason {
    FundMissing,      // empty, blank or unknown; creation only
    DateMissing,      // empty or blank
    DateInvalid,      // not a valid YYYY-MM-DD date; a one-digit month or day is accepted
    NothingSelected,  // no procedure
    ProcedureRefused, // FPM-120 — a procedure the group cannot hold
}

// FPM-300B — what an edit did; wire: { outcome: "Updated", group } | { outcome: "Unchanged" }
enum FundPaymentGroupEdit {
    Updated { group: FundPaymentGroup },
    Unchanged,  // nothing written, no event published
}

// FPM R10 — a fund-payment group aggregate
struct FundPaymentGroup {
    id: String,
    fund_id: String,
    payment_date: String,   // ISO date YYYY-MM-DD
    total_amount: i64,      // sum of procedure amounts; recomputed on every change (FPM R4)
    lines: Vec<FundPaymentLine>,
    status: FundPaymentGroupStatus,
    is_locked: bool,        // derived from status; true when BankPaid (FPM R10)
    origin: GroupOrigin,    // set once at creation (REF-240)
}

// FPM-100 — the two lists of the edit window
struct FundPaymentGroupEditData {
    current_procedures: Vec<Procedure>,    // held by the group
    available_procedures: Vec<Procedure>,  // Created, of the same fund, not in the group
}

// REF-240 — where a group comes from
enum GroupOrigin { Payment, Refund }  // wire: "PAYMENT" | "REFUND"

struct FundPaymentLine {
    id: String,
    fund_payment_group_id: String,
    procedure_id: String,
}

// wire: "ACTIVE" | "BANK_PAID"
enum FundPaymentGroupStatus {
    Active,   // editable
    BankPaid, // locked — a bank transfer has been confirmed for this group
}
```

## Events

| Event                     | Trigger                                                                                                                                                                                                          |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ProcedureUpdated`        | After `create_fund_payment_group`, `update_fund_payment_group_with_procedures`, `delete_fund_payment_group` — procedure statuses and payment fields change; none after a refusal or an edit answered `Unchanged` |
| `FundPaymentGroupUpdated` | After `create_fund_payment_group`, `update_fund_payment_group_with_procedures`, `delete_fund_payment_group`; none after a refusal or an edit answered `Unchanged`                                                |
| `FundUpdated`             | After `add_fund`, `update_fund`, `delete_fund`                                                                                                                                                                   |
| `PatientUpdated`          | After `delete_fund` (PRO-290)                                                                                                                                                                                    |

## Changelog

- 2026-12-24 — #1039, PRO-292A to PRO-292C: `add_fund` and `update_fund` answer `IdentifierAlreadyUsed` for a fund recorded in another spelling; no signature change.
- 2026-12-24 — #368: `get_fund_payment_group_edit_data` and `FundPaymentGroupEditData` moved here from `fund-payment-reconciliation-contract.md`, `get_created_procedures_by_fund` and `read_procedures_by_ids` from `procedure-orchestration-contract.md`; `read_all_fund_payment_groups` lists `DatabaseError`; no signature change.
- 2026-12-19 — #548: `create_fund_payment_group` and `update_fund_payment_group_with_procedures` refuse a procedure the group cannot hold (`ProcedureRefused`, FPM-120) and, on creation, an unknown fund (`FundMissing`); `LineProcedureIdEmpty` is no longer answered; the three writes are one transaction each; the order of the refusals is fixed.
- 2026-12-13 — #600: `GroupHoldsRefund` also for a group that holds a linked refund's procedure (REF-257).
- 2026-12-13 — #896: `GroupHoldsRefund` on `update_fund_payment_group_with_procedures` and `delete_fund_payment_group` (REF-257).
- 2026-12-06 — Modified by `fund-payment-manual-match` spec (FPM-200, FPM-300A, FPM-300B, #352): `create_fund_payment_group` and `update_fund_payment_group_with_procedures` refuse every invalid field at once (`FundPaymentGroupInvalid { reasons }`); the edit returns `FundPaymentGroupEdit`, `Unchanged` for an edit that changes nothing. Errors listed as the code sends them: `FundNotFound`, `ProcedureNotFound`, `ProcedureNotInCreatedStatus`, `NoProceduresSelected` and `InvalidDateFormat` were never sent and are gone; `PaymentGroupNotFound { fund_payment_group_id }`, `DatabaseError` and, on the update, `LineProcedureIdEmpty` (#548) are listed; `BankPayed` corrected to `BankPaid`, as the wire sends `BANK_PAID`.
- 2026-11-07 — Modified by `fund-payment-manual-match` spec (FPM-400, #586): `delete_fund_payment_group` really deletes the group; no signature change.
- 2026-11-02 — Modified by `fund-payment-manual-match` spec (FPM-400, #585): `delete_fund_payment_group` really deletes the group's lines; no signature change.
- 2026-10-18 — Modified by `overpayment` spec (REF-240, ticket #355): `FundPaymentGroup` carries `origin` (`GroupOrigin`); `delete_fund_payment_group` answers `RefundGroupProtected` from the use case, its errors listed as the code sends them
- 2026-10-14 — Modified by `procedure-orchestration` spec (DEBT-042): delete_fund
- 2026-11-08 — `delete_fund` (#590, PRO-291): a fund is really deleted; a fund in use is refused with `FundInUse`.
- 2026-12-19 — #857: `create_fund_payment_group` cites PRO-342A, PRO-343 and PRO-343B, the write-off it clears or keeps; no signature change.
