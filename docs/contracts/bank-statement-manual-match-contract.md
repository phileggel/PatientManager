# Contract — Bank Statement Manual Match

> Domain: bank-statement-manual-match
> Last updated by: `bank-statement-manual-match` spec (BSM-070 to BSM-073, ticket #938), 2026-12-19

> Wire errors are the composite `BankManualMatchError` (untagged union of `BankError`, `FundError`, `ProcedureError`, and the use-case `BankManualMatchTask`). Each variant serializes as `{ "code": "<Variant>", ... }`; the rows below list the codes reachable per command. `DatabaseError` is the shared infra catch-all and may surface on any command that touches a repository.

## Commands

### `get_unsettled_fund_groups` — R6, BSM-070

Returns fund-payment groups not yet reconciled at the bank level whose payment date falls within 7 days preceding `transfer_date`, newest payment date first, then ascending id. Populates the initial group selection UI.

- **Args:** `transfer_date: String`
- **Returns:** `Vec<FundGroupCandidate>`
- **Errors:** `InvalidTransferDateFormat`, `DatabaseError`

---

### `get_all_unsettled_fund_groups` — R12, BSM-070

Returns all fund-payment groups not yet reconciled at the bank level, no date constraint, in the same order. Used for the "Broaden search" modal.

- **Args:** —
- **Returns:** `Vec<FundGroupCandidate>`
- **Errors:** `DatabaseError`

---

### `get_fund_groups_by_ids` — R21

Returns `FundGroupCandidate` details for a given set of IDs. Used in the fund wire's edit modal to display currently linked groups (in `BankPaid` status) as pre-selected items.

- **Args:** `group_ids: Vec<String>`
- **Returns:** `Vec<FundGroupCandidate>`
- **Errors:** `DatabaseError` (unknown IDs are silently skipped, not an error)

---

### `get_fund_groups_total` — BSM-072, BSM-073

Returns what a selection of groups would total: their total amounts, each id counted once, whatever the group's status. An unknown id adds nothing. Used for the amount of the fund wire window's button.

- **Args:** `group_ids: Vec<String>`
- **Returns:** `i64` (0 for an empty selection)
- **Errors:** `DatabaseError`

---

### `create_fund_transfer` — R6, R7, BSM-020, BSM-021, BSM-028, BSM-029, BSM-034, BSM-037, BSM-037A, BSM-038

Creates a `FundWire` bank entry linked to the given group IDs. On success: procedures move `Reconciled` → `FundPaid` / `PartiallyReconciled` → `PartiallyFundPaid`, a linked refund's stays `OverpaymentRefund` (REF-258); groups move to `BankPaid` and become locked; procedures' `confirmed_payment_date` is set to the transfer date and `payment_method` to `BankTransfer`.

- **Args:** `bank_account_id: String, transfer_date: String, group_ids: Vec<String>`
- **Returns:** `BankManualMatchResult`
- **Errors:** `BankEntryInvalid { reasons }` (BSM-020, answered first, nothing read), `PaymentGroupNotFound`, `AmountNotPositive`, `BankAccountNotFound` (a technical account included, BAC-055A), `BankPaymentAlreadyConfirmed { fund_payment_group_id }` (BSM-037), `ProcedureStatusNotReconciled { procedure_id }` (BSM-037A), `DatabaseError`

---

### `update_fund_transfer` — R9, R10, R11, BSM-055, BSM-028, BSM-029, BSM-030, BSM-031, BSM-034, BSM-035, BSM-037, BSM-037A, BSM-038

Updates the date and/or group composition of an existing fund wire. Newly added groups receive the same status effects as creation (R10 → R7); removed groups are rolled back as in deletion (R11 → R8). Amount recomputed from the final group set.

- **Args:** `transfer_id: String, new_transfer_date: String, new_group_ids: Vec<String>`
- **Returns:** `BankEntryEdit` — `Unchanged` when the date and the groups (as a set, order aside) equal the stored ones (BSM-031), decided after `TransferNotFound` and `WrongTransferType`, before any write
- **Errors:** `BankEntryInvalid { reasons }` (BSM-030, answered first, nothing read), `TransferNotFound`, `WrongTransferType` (R4), `PaymentGroupNotFound`, `AmountNotPositive`, `BankAccountNotFound`, `BankPaymentAlreadyConfirmed { fund_payment_group_id }` (BSM-037), `ProcedureStatusNotReconciled { procedure_id }` (BSM-037A), `DatabaseError`

---

### `delete_fund_transfer` — R5, R8, BSM-040, BSM-055

Hard-deletes a fund wire and rolls back all linked groups: procedures revert `FundPaid` → `Reconciled` / `PartiallyFundPaid` → `PartiallyReconciled`, a linked refund's stays `OverpaymentRefund` (REF-258); groups return to `Active` and unlock; procedures' `payment_method` and `confirmed_payment_date` are cleared, their `fund_reconciliation_date` and `paid_amount` stay. The deletion, its links and the rollback are one unit of work (BSM-040).

- **Args:** `transfer_id: String`
- **Returns:** `()`
- **Errors:** `TransferNotFound`, `WrongTransferType` (R4), `DatabaseError`

---

### `get_transfer_fund_group_ids` — R21

Returns the IDs of groups currently linked to a fund wire. Used alongside `get_fund_groups_by_ids` to pre-populate the edit modal.

- **Args:** `transfer_id: String`
- **Returns:** `Vec<String>`
- **Errors:** `DatabaseError`

---

### `get_fund_wires` — BSM-060

Returns every bank entry of type `FundWire`, each with the number of fund-payment groups it settles: its links (BSM-038), whatever the groups' status; a wire that settles none carries 0. Other bank entry types are not listed. The latest `transfer_date` comes first, as `read_direct_payments` (`bank-contract.md`); each wire carries its own count.

- **Args:** —
- **Returns:** `Vec<FundWireSettlement>`
- **Errors:** `DatabaseError`

---

### `get_open_procedures_of_fund` — BSM-050

Returns the open procedures of a fund (BAS-112's definition and order: the oldest procedure date first, then the procedure id), with no date bound: what a wire of a fund with no payment statement can settle. An unknown fund answers an empty list.

- **Args:** `fund_id: String`
- **Returns:** `Vec<FundWireProcedureCandidate>`
- **Errors:** `DatabaseError`

---

### `create_fund_wire_from_procedures` — BSM-051, BSM-052, BSM-053, BSM-054, BSM-056, BSM-028

Records a `FundWire` bank entry on open procedures of one fund: creates the fund's payment group (dated on the wire, total = Σ billed, one line per procedure), settles it with the wire (`BankPaid`, locked) and moves each procedure `Created` → `FundPaid` (`payment_method` `BankTransfer`, `confirmed_payment_date` and `fund_reconciliation_date` = the wire's date, `paid_amount` = billed). The group, its lines, the wire, its link and the procedures are one unit of work (BSM-054).

- **Args:** `bank_account_id: String, transfer_date: String, fund_id: String, procedure_ids: Vec<String>`
- **Returns:** `BankManualMatchResult` — `linked_count` is the number of procedures
- **Errors:** `BankEntryInvalid { reasons }` (BSM-052, answered first, nothing read), `ProcedureNotOpen { procedure_id }` (BSM-053; an unknown or missing fund has no open procedure; answered before the account is read), `ProcedureStatusNotCreated { procedure_id }` (defensive: a procedure paid between the check and the write), `BankAccountNotFound` (a technical account included, BAC-055A), `DatabaseError`

---

### `get_eligible_procedures_for_direct_payment` — R14, BSM-071

Returns procedures in `Created` status whose `procedure_date` is within 7 days preceding `payment_date`, newest procedure date first, then ascending id. Populates the initial procedure selection UI for direct payments.

- **Args:** `payment_date: String`
- **Returns:** `Vec<DirectPaymentProcedureCandidate>`
- **Errors:** `InvalidTransferDateFormat`, `DatabaseError`

---

### `get_all_eligible_procedures_for_direct_payment` — R20, BSM-071

Returns all procedures in `Created` status with no date constraint, in the same order. Used for the "Broaden search" modal in the direct payment UI.

- **Args:** —
- **Returns:** `Vec<DirectPaymentProcedureCandidate>`
- **Errors:** `DatabaseError`

---

### `get_procedures_by_ids` — R21

Returns `DirectPaymentProcedureCandidate` details for a given set of IDs. Used in the direct-payment edit modal to display currently linked procedures (in `DirectlyPaid` status) as pre-selected items.

- **Args:** `procedure_ids: Vec<String>`
- **Returns:** `Vec<DirectPaymentProcedureCandidate>`
- **Errors:** `DatabaseError` (unknown IDs are silently skipped, not an error)

---

### `get_procedures_total` — BSM-072, BSM-073

Returns what a selection of procedures would total: their billed amounts, each id counted once, whatever the procedure's status. An unknown id adds nothing. Used for the amount of a direct payment's button and of a wire recorded on open procedures.

- **Args:** `procedure_ids: Vec<String>`
- **Returns:** `i64` (0 for an empty selection)
- **Errors:** `DatabaseError`

---

### `create_direct_transfer` — R13, R14, R15, BSM-020, BSM-021, BSM-026, BSM-027, BSM-028, BSM-029, BSM-034, BSM-036, BSM-039

Creates a direct payment bank entry (`PATIENT_CHECK`, `PATIENT_CREDIT_CARD`, or `PATIENT_CASH`) linked to the given procedure IDs. The backend stores it on the technical account of its type (`cash-account-default`, `check-account-default` or `card-account-default`), whatever `bank_account_id` it is sent, even an unknown one (BSM-026, BAC-056); the screen sends an empty one. On success: each procedure moves to `DirectlyPaid`; `payment_method`, `confirmed_payment_date`, and `paid_amount` are set according to the type mapping in `BankEntryType`.

> REF-080: `FundOutgoingWire` (refund-only) is rejected — `RefundOnlyVariantRejected` is returned. BSM-027: `FundWire` is rejected — `WrongTransferType`. The account of either is asked like any non-direct type's (BSM-020), so an empty one answers `AccountMissing` first.

- **Args:** `bank_account_id: String, transfer_date: String, transfer_type: BankEntryType, procedure_ids: Vec<String>`
- **Returns:** `BankManualMatchResult`
- **Errors:** `BankEntryInvalid { reasons }` (BSM-020, answered first, nothing read), `RefundOnlyVariantRejected` (REF-080), `WrongTransferType` (BSM-027), `ProcedureNotFound { procedure_id }` (BSM-036), `AmountNotPositive`, `ProcedureStatusNotCreated { procedure_id }` (BSM-039), `DatabaseError`

---

### `update_direct_transfer` — R17, R18, R19, BSM-028, BSM-029, BSM-030, BSM-031, BSM-034, BSM-035, BSM-036, BSM-039

Updates the date and/or procedure composition of an existing direct payment. Newly added procedures receive the same effects as creation (R18); removed procedures are rolled back as in deletion (R19). Amount recomputed.

- **Args:** `transfer_id: String, new_transfer_date: String, new_procedure_ids: Vec<String>`
- **Returns:** `BankEntryEdit` — `Unchanged` when the date and the procedures (as a set, order aside) equal the stored ones (BSM-031), decided after `TransferNotFound` and `WrongTransferType`, before any write
- **Errors:** `BankEntryInvalid { reasons }` (BSM-030, answered first, nothing read), `TransferNotFound`, `WrongTransferType` (R4), `ProcedureNotFound { procedure_id }` (BSM-036), `AmountNotPositive`, `BankAccountNotFound`, `ProcedureStatusNotCreated { procedure_id }` (BSM-039), `DatabaseError`

---

### `delete_direct_transfer` — R5, R16, BSM-040

Hard-deletes a direct payment and rolls back all linked procedures to `Created` status, clearing `payment_method`, `confirmed_payment_date`, and `paid_amount`. The deletion, its links and the rollback are one unit of work (BSM-040).

- **Args:** `transfer_id: String`
- **Returns:** `()`
- **Errors:** `TransferNotFound`, `WrongTransferType` (R4), `DatabaseError`

---

### `get_transfer_procedure_ids` — R21

Returns the IDs of procedures currently linked to a direct payment. Used alongside `get_procedures_by_ids` to pre-populate the edit modal.

- **Args:** `transfer_id: String`
- **Returns:** `Vec<String>`
- **Errors:** `DatabaseError`

---

## Shared Types

```rust
// BankEntry and BankAccount are defined in bank-contract.md (context/bank)

// R2 — transfer/payment type; governs which flow applies and what payment_method is set on procedures
enum BankEntryType {
    FundWire,           // a fund's wire — procedures receive payment_method = BankTransfer
    PatientCheck,       // direct payment — on the `check` technical account (BSM-026); payment_method = Check
    PatientCreditCard,  // direct payment — on the `card` technical account (BSM-026); payment_method = BankCard
    PatientCash,        // direct payment — on the `cash` technical account (BSM-026); payment_method = Cash
    FundOutgoingWire,   // reserved for overpayment refund (REF-080); not creatable in this flow (R2)
}

// BSM-060 — a fund's wire and the number of groups it settles, 0 when none.
struct FundWireSettlement {
    wire: BankEntry,
    settled_group_count: u32,
}

// R6, R12, R21 — a fund-payment group eligible for a fund's wire
struct FundGroupCandidate {
    group_id: String,
    fund_id: String,
    payment_date: String,   // ISO date YYYY-MM-DD
    total_amount: i64,      // group total in thousandths of a euro
}

// R14, R20, R21 — a procedure eligible for a direct payment
struct DirectPaymentProcedureCandidate {
    procedure_id: String,
    patient_id: String,
    procedure_date: String,  // ISO date YYYY-MM-DD
    billed_amount: i64,      // thousandths of a euro
}

// BSM-050 — an open procedure of a fund, for a wire with no payment statement
struct FundWireProcedureCandidate {
    procedure_id: String,
    patient_name: String,    // the patient's display name; empty when the patient has none
    procedure_date: String,  // ISO date YYYY-MM-DD
    billed_amount: i64,      // thousandths of a euro, always positive
}

// R7, R10, R11, R15, R18, R19, BSM-051 — result of a create/update operation with linked items
struct BankManualMatchResult {
    transfer_id: String,
    linked_count: usize,  // number of groups or procedures linked; for BSM-051, the procedures of the created group
}

// BSM-031 — what an edit did; wire: { outcome: "Updated", result } | { outcome: "Unchanged" }
enum BankEntryEdit {
    Updated { result: BankManualMatchResult },
    Unchanged,  // nothing written, no event published
}

// BSM-020, BSM-030 — BankError::BankEntryInvalid { reasons: Vec<BankEntryInvalidReason> },
// one reason per refused field, at most one of DateMissing / DateInvalid
enum BankEntryInvalidReason {
    AccountMissing,   // empty or blank; creation only, not for a direct payment (R13: the backend sets its account)
    DateMissing,      // empty or blank
    DateInvalid,      // not a valid YYYY-MM-DD date (a one-digit month or day is accepted, BSM-020)
    NothingSelected,  // no group or procedure
}
```

## Events

An edit answered `Unchanged` (BSM-031), or a creation or edit refused or failed (BSM-034), or a failed deletion (BSM-040), publishes none of them.

| Event                     | Trigger                                                                                                                                         |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `ProcedureUpdated`        | After create/update/delete of either transfer type — procedure status or payment fields changed                                                 |
| `FundPaymentGroupUpdated` | After create/update/delete of a fund wire — group status or lock state changed; a group created by `create_fund_wire_from_procedures` (BSM-051) |
| `BankEntryUpdated`        | After any write operation — `BankEntry` records created or removed                                                                              |

## Changelog

- 2026-12-13 — #600, REF-258: a linked refund's procedure takes the wire's fields and keeps its status.
- 2026-11-29 — #733: `get_fund_wires` and `FundWireSettlement` (BSM-060).
- 2026-11-22 — #602: `create_fund_transfer` and `update_fund_transfer` answer `ProcedureStatusNotReconciled { procedure_id }` for a group holding a procedure neither reconciled nor partially reconciled (BSM-037A); `delete_fund_transfer` clears the confirmed payment date (R8). No signature change.
- 2026-11-21 — #712: added `get_open_procedures_of_fund` (BSM-050) and `create_fund_wire_from_procedures` (BSM-051 to BSM-054), with `FundWireProcedureCandidate` and the `ProcedureNotOpen` code.
- 2026-11-21 — #644: status, field and bank entry names as the glossary spells them; R12, R20 and R21 are now backend rules of the spec; `AmountNotPositive` is BSM-029; no signature change.
- 2026-11-14 — #640: `create_fund_transfer` and `update_fund_transfer` refuse a group already settled or locked (`BankPaymentAlreadyConfirmed`, BSM-037); `create_direct_transfer` refuses `FundWire` (`WrongTransferType`, BSM-027); both direct commands refuse a procedure not `Created` (`ProcedureStatusNotCreated`, BSM-039); the four create and update commands take a repeated id once (BSM-028); storage keeps one bank entry per group (BSM-038), and an upgrade over a double link stops (BSM-038A).
- 2026-11-07 — BSM-040 (#601): the two delete commands write in one unit of work; a failed deletion publishes no event.
- 2026-11-01 — BSM-034 to BSM-036 (#461): the four create and update commands write in one unit of work; a refused or failed command publishes no event; a direct selection with an unknown or deleted procedure answers `ProcedureNotFound { procedure_id }`.
- 2026-10-19 — Modified by `bank-statement-manual-match` spec (BSM-020 to BSM-031, ticket #351): the four create/update commands answer `BankEntryInvalid { reasons }` first, `InvalidTransferDateFormat` no longer reached; the two update commands return `BankEntryEdit`; the `PATIENT_CASH` account line follows the code
- 2026-05-02 — Added by `bank-statement-manual-match` spec: get_cash_bank_account_id, get_unsettled_fund_groups, get_all_unsettled_fund_groups, get_fund_groups_by_ids, create_fund_transfer, update_fund_transfer, delete_fund_transfer, get_transfer_fund_group_ids, get_eligible_procedures_for_direct_payment, get_all_eligible_procedures_for_direct_payment, get_procedures_by_ids, create_direct_transfer, update_direct_transfer, delete_direct_transfer, get_transfer_procedure_ids
- 2026-05-02 — Rescoped: read_all_bank_transfers moved to bank-contract.md (context/bank); BankEntry/BankAccount types moved there too
- 2026-06-09 — Typed-error migration: per-command Errors columns now list the real wire-visible `BankManualMatchError` variant codes (`BankError`/`FundError`/`ProcedureError`/`WrongTransferType`), replacing the pre-implementation aspirational names
- 2026-10-24 — `create_direct_transfer`: a `PATIENT_CASH` creation stores `cash-account-default`, whatever account it is sent (BSM-026, #455)
- 2026-11-08 — #518: `create_direct_transfer` puts every direct payment on its type's technical account (BSM-026, BAC-056) and no longer answers `BankAccountNotFound`; `create_fund_transfer` refuses a technical account as unknown (BAC-055A).
- 2026-11-08 — `BankEntryType`: the refund variant is `FundOutgoingWire`, as the code names it (release sweep).
- 2026-12-19 — #744: `update_fund_transfer` and `delete_fund_transfer` cite BSM-055 (a wire of BSM-051 is edited and deleted as any); the #712 line above added BSM-051 to BSM-056; `linked_count` is `usize` and `DirectPaymentProcedureCandidate.billed_amount` an `i64`, as the code sends them. No signature change.
- 2026-12-19 — #938: added `get_fund_groups_total` and `get_procedures_total` (BSM-072, BSM-073); the four candidate reads answer in BSM-070's and BSM-071's order.
- 2026-12-23 — #656: `get_fund_wires` names `read_direct_payments`, which replaces `read_all_bank_transfers`; no change of its own.
