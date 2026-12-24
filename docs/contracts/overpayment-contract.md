# Contract — Overpayment

> Domain: overpayment
> Last updated by: #442, 2026-12-24

## Commands

### `create_overpayment` — REF-050 to REF-160, REF-261

One transaction (ADR-003). A written-off source keeps its write-off and its date (REF-261, PRO-343). Creates the full refund chain in sequence:

1. Refund `Procedure` with the received amount, negative (REF-020), and `OverpaymentRefund` status (REF-090)
2. Refund `FundPaymentGroup` — `BankPaid`, locked (REF-100)
3. Refund `BankEntry` — `PatientCreditCard`, `PatientCheck` or `FundOutgoingWire` (REF-110)
4. The link between that group and that bank entry (REF-120)
5. `ProcedureRefund` link (REF-130)
6. Source procedure status → `Overpaid` (REF-160)

Refuses an unknown or ineligible source (REF-010) or one with no fund (REF-011); the refund date (REF-030), payment method (REF-060), bank account presence (REF-070) and reason (REF-040), every reason at once and before anything is written (REF-045); an unknown or technical account (REF-070). The order between these three is not fixed (#353); the code judges the source, then the form, then the account today. A date with a one-digit month or day is read as `YYYY-MM-DD`. If the refund's group cannot be built, nothing is written (`RefundGroupInvalid`); no input leads there today. If a later step fails, all changes roll back. REF-020 (full-amount constraint) is structurally enforced: `CreateOverpaymentRequest` carries no client-submitted amount — the refund always equals what the source received, its `paid_amount`, or `billed_amount` when none is stored, making partial refunds impossible by construction.

- **Args:** `CreateOverpaymentRequest`
- **Returns:** `()`
- **Errors:** `SourceProcedureNotFound`, `SourceNotRefundable` (REF-010), `OverpaymentInvalid { reasons }` (REF-045), `BankAccountNotFound` (REF-070), `SourceHasNoFund` (REF-011), `RefundGroupInvalid` (REF-100), `DatabaseError`

---

### `check_overpayment` — REF-046

Reads a refund as `create_overpayment` would and writes nothing: refuses an unknown source, then gives every REF-045 reason at once, or accepts. It does not judge the source's eligibility (REF-010, REF-011) or an unknown or technical account (REF-070): recording does, and judges the refund again.

- **Args:** `CreateOverpaymentRequest`
- **Returns:** `()`
- **Errors:** `SourceProcedureNotFound`, `OverpaymentInvalid { reasons }` (REF-045), `DatabaseError`

---

### `cancel_overpayment` — REF-210, REF-256, REF-259, REF-261

One transaction (ADR-003). Reversal cascade in order: revert the source procedure: `ProcedureRefund.previous_payment_status`, then the status and payment fields its wire, deleted, edited or recorded again since, leaves (REF-259), delete `ProcedureRefund` link, delete the link between the refund's group and its bank entry, delete the refund's bank entry, delete refund fund-payment group and its lines, delete refund procedure. For a linked refund (REF-256), it only reverts the source, deletes the `ProcedureRefund` and gives the line back to its fund payment: `Reconciled`, or `FundPaid` when a bank entry settles it. Always identified by `source_procedure_id`. If any step fails, all changes roll back. A written-off source keeps its write-off and its date (REF-261, PRO-343).

- **Args:** `CancelOverpaymentRequest`
- **Returns:** `()`
- **Errors:** `RefundRecordNotFound`, `SourceProcedureNotFound`, `DatabaseError`

---

### `get_refund_source` — REF-020, REF-075

What the refund form shows of its source, read when it opens: the amount a refund takes back, and the bank account of the source's original bank entry, as REF-075 defines it, which pre-fills the selector when several accounts exist. It does not judge the source's eligibility (REF-010): recording does. An unknown source is refused: it has no amount to show.

- **Args:** `source_procedure_id: String`
- **Returns:** `RefundSource`
- **Errors:** `SourceProcedureNotFound`, `DatabaseError`

---

### `get_refund_sources` — REF-251, REF-252

The procedures a validated negative line may take back, named by the line's procedure: the exact ones, the most recent first, then the nearby ones, the line's patient's first, then the closest date. Each comes with its gap. The line's fund is any recorded fund whose identifier holds the same words, case and accents ignored (FPA-055). Empty lists when nothing matches.

- **Args:** `refund_procedure_id: String`
- **Returns:** `RefundSourceList`
- **Errors:** `LineNotLinkable` (REF-254), `DatabaseError`

---

### `link_refund` — REF-250, REF-253, REF-254, REF-261

One transaction (ADR-003). Records the `ProcedureRefund` with the line's fund payment and no bank entry, the source becomes `Overpaid`, the line's procedure `OverpaymentRefund` with the source's procedure type. No amount, date, patient or fund payment changes. A written-off source keeps its write-off and its date (REF-261, PRO-343).

- **Args:** `LinkRefundRequest`
- **Returns:** `()`
- **Errors:** `SourceProcedureNotFound`, `SourceNotRefundable` (REF-010), `LineNotLinkable` (REF-254), `DatabaseError`

---

### `get_linked_refund` — REF-250, REF-256

The linked refund a procedure is the source or the line of, with what its cancellation would give back; `null` when it has none, or a refund that is not a linked one.

- **Args:** `procedure_id: String`
- **Returns:** `LinkedRefund` (optional)
- **Errors:** `SourceProcedureNotFound`, `DatabaseError`

---

### `get_procedure_refund_by_refund_procedure` — REF-210

Returns the `ProcedureRefundInfo` for a given refund procedure ID. Used by the `OverpaymentRefund` modal to resolve the `source_procedure_id` before initiating cancellation (REF-210).

- **Args:** `refund_procedure_id: String`
- **Returns:** `ProcedureRefundInfo` (optional — `null` if not found)
- **Errors:** `DatabaseError`

---

## Shared Types

`ProcedureStatus` is the one of `procedure-orchestration-contract.md`.

```rust
// REF-050 — request to create a full overpayment refund
struct CreateOverpaymentRequest {
    source_procedure_id: String,
    refund_date: String,          // ISO date YYYY-MM-DD; read per REF-045 (REF-030)
    transfer_type: String,        // domain enum name: "CreditCard", "Check", or "OutgoingWire" (REF-060)
    bank_account_id: String,      // resolved per REF-070
    reason: Option<String>,       // max 255 chars (REF-040)
}

// REF-045 — `OverpaymentInvalid { reasons: Vec<OverpaymentInvalidReason> }`: why a refund is refused, each tied to its field; at most one date reason
enum OverpaymentInvalidReason {
    DateMissing,          // refund_date empty or blank
    DateInvalid,          // not a valid YYYY-MM-DD date; a one-digit month or day is accepted
    DateInFuture,         // after today's local date (REF-030)
    DateBeforePayment,    // before the source's confirmed_payment_date (REF-030)
    TransferTypeMissing,  // transfer_type empty or blank
    TransferTypeRejected, // not one REF-060 accepts
    BankAccountMissing,   // bank_account_id empty or blank (REF-070)
    ReasonTooLong,        // over 255 code points (REF-040)
}

// REF-210 — request to cancel an overpayment; always by source_procedure_id
struct CancelOverpaymentRequest {
    source_procedure_id: String,
}

// REF-253 — request to link a negative line to the procedure it takes back
struct LinkRefundRequest {
    source_procedure_id: String,
    refund_procedure_id: String, // the procedure of the negative line
}

// REF-251, REF-252 — the sources of a negative line, each list in its order
struct RefundSourceList {
    exact: Vec<RefundSourceCandidate>,
    nearby: Vec<RefundSourceCandidate>,
}

struct RefundSourceCandidate {
    procedure_id: String,
    patient_name: Option<String>,
    ssn: Option<String>,
    procedure_date: String,          // ISO date YYYY-MM-DD
    received_amount: i64,            // REF-020, in thousandths of a euro
    payment_status: ProcedureStatus,
    gap: i64,                        // received beyond the line's amount; negative when less
}

// REF-250 — a linked refund, as the windows of its two procedures show it
struct LinkedRefund {
    source_procedure_id: String,
    source_patient_id: String,
    source_procedure_date: String,                 // ISO date YYYY-MM-DD
    source_received_amount: i64,
    source_status_once_cancelled: ProcedureStatus, // REF-259, read now
    refund_amount: i64,                            // the line's amount, negative
    payment_date: String,                          // of the fund payment that holds the line
}

// REF-020, REF-075 — the source of a refund, as its form shows it
struct RefundSource {
    refund_amount: i64,              // received by the source, in thousandths of a euro
    bank_account_id: Option<String>, // null if not resolvable
}

// REF-130, REF-140 — the immutable link record between source and refund procedure
struct ProcedureRefundInfo {
    id: String,
    source_procedure_id: String,
    refund_procedure_id: String,
    refund_date: String,                      // ISO date YYYY-MM-DD
    reason: Option<String>,
    previous_payment_status: ProcedureStatus, // used by REF-210 to revert the source
}
```

## Events

Each is published once the command's transaction is committed; none after a refusal, a failure or a read. The cancellation of a linked refund publishes `ProcedureUpdated` only: its fund payment does not change (REF-256).

| Event                     | Trigger                                                   |
| ------------------------- | --------------------------------------------------------- |
| `ProcedureUpdated`        | `create_overpayment`, `cancel_overpayment`, `link_refund` |
| `FundPaymentGroupUpdated` | `create_overpayment`, `cancel_overpayment`                |
| `BankEntryUpdated`        | `create_overpayment`, `cancel_overpayment`                |

## Changelog

- 2026-12-24 — #442: `create_overpayment` gives `RefundGroupInvalid`, not `DatabaseError`, when the refund's group cannot be built; the bank entry under its glossary name; no signature change.
- 2026-12-24 — #1039, REF-251: a source of a fund recorded twice is exact under either spelling; no signature change.
- 2026-12-19 — #927: `create_overpayment`, `link_refund` and `cancel_overpayment` keep a written-off source's write-off and its date (REF-261); no signature change.
- 2026-12-13 — #871: removed `get_procedure_refund_by_source`, which no rule backed and nothing called.
- 2026-12-13 — #600, REF-250 to REF-254, REF-256: added `get_refund_sources`, `link_refund` and `get_linked_refund`; `cancel_overpayment` cancels a linked refund too.
- 2026-12-13 — #896: a refund takes back what was received (REF-020); `ImportFundPaid` is eligible (REF-010); a cancellation follows the wire (REF-259); `get_refund_source` replaces `get_source_bank_account` and adds the amount.
- 2026-12-13 — #390, REF-050, REF-210: each cascade is one transaction; `cancel_overpayment` lists `DatabaseError`; a source with no fund is refused before any write (REF-011); the fund payment and bank entry events are listed, none after a refusal or a failure.
- 2026-12-06 — #353, REF-045, REF-046: `create_overpayment` gives every form refusal at once (`OverpaymentInvalid { reasons }`), replacing `InvalidRefundDate`, `ReasonTooLong`, `TransferTypeRejected` and `BankAccountRequired`; `DatabaseError` and REF-011 listed. Added `check_overpayment`.
- 2026-11-21 — #644: the refund group's status is spelled `BankPaid`, as the glossary.
- 2026-11-14 — #646: REF-200 is the edit rule of a refund procedure (REF-190 vacant); `get_procedure_refund_by_refund_procedure` cites REF-210, `get_source_bank_account` REF-075; `get_procedure_refund_by_source` has no rule and no caller, its removal owed. No signature, type or error change.
- 2026-11-01 — The cascades' atomicity marked as not yet shipped (ADR-002 until #390).
- 2026-11-01 — `get_source_bank_account`: says bank entry, the glossary term.
- 2026-11-01 — Added `get_source_bank_account` (REF-070, #458).
- 2026-05-31 — Reconcile error names with typed implementation: `ProcedureNotEligible`→`SourceNotRefundable`, `InvalidPaymentMethod`→`TransferTypeRejected`, `RefundNotFound`→`RefundRecordNotFound`; drop stale `PartialRefundNotSupported` (REF-020 structurally enforced); add `BankAccountRequired` and `SourceHasNoFund` variants.
- 2026-05-02 — Added by `overpayment` spec: create_overpayment, cancel_overpayment, get_procedure_refund_by_source, get_procedure_refund_by_refund_procedure
