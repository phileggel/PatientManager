# Business Rules — Manual Reconciliation (FPM)

## Context

A practitioner receives transfers from health-insurance funds (CPAM, etc.) as payment for reimbursed procedures. This feature lets the user **manually group** procedures into a fund-payment group, in order to trace the link between the procedures performed and the payments received from the fund.

This document covers exclusively the **manual flow**: creating, editing, and deleting groups from the user interface.

---

## Business Rules

### Procedure status lifecycle (010)

**FPM-010 (R0) — Status lifecycle (backend)**: A procedure's status evolves in two stages, coming from two distinct features:

- **Stage 1 — Fund reconciliation** (manual or automatic): the procedure goes from `Created` to `Reconciliated` (full payment accepted) or `PartiallyReconciled` (disputed amount). In both cases, `fund_reconciliation_date` and `actual_payment_amount` are populated.
- **Stage 2 — Bank reconciliation** (`bank-statement-match` feature): when the transfer is detected on the bank statement, the procedure moves to its final status: `Reconciliated` → `FundPayed`, `PartiallyReconciled` → `PartiallyFundPayed`.

A group becomes locked as soon as one of its procedures reaches Stage 2 (see FPM-330).

> **Declared exception (2026-07-31)** — bank-born groups (`bank-statement-auto-match` BAS-115; a wire entered by hand, `bank-statement-manual-match` BSM-051): for a fund that never issues a bordereau, Stage 1 is folded into the bank settlement — the procedure moves `Created` → `FundPaid` in one step, with `fund_reconciliation_date` and `paid_amount` populated at that moment, and the group is born already at Stage 2 (locked, `BankPaid`).

### Procedure eligibility (100–110)

**FPM-100 (R1) — Procedures eligible for selection (backend)**: Only procedures in `Created` status can be added to a group, whether at creation or edit time. On edit, the picker shows two distinct sections: procedures already in the group (`Reconciliated` or `PartiallyReconciled`, removable) and available procedures (`Created`, addable). Procedures in any other status (`FundPayed`, `PartiallyFundPayed`, etc.) are excluded.

**FPM-110 (R2) — Fund membership (backend)**: Procedures offered for selection are filtered by fund. Only procedures associated with the fund chosen for the group are offered.

### Group creation (200–220)

**FPM-200 (R3) — Creation refusals, all at once (backend)**: Creating a group is refused when its fund is missing, its payment date is missing (a blank date counts as missing), its payment date is not a valid `YYYY-MM-DD` date (a month or day of one digit is accepted: `2026-3-5` is kept as `2026-03-05`), or no procedure is selected. Every reason is given in one answer, each tied to its field, and nothing is written.

**FPM-210 (R4) — Computed total amount (backend)**: The group's total amount is always equal to the sum of the `procedure_amount` of the associated procedures. It is not entered manually and is recomputed on every change to the procedure list. In the manual flow, since `actual_payment_amount` is populated with `procedure_amount` on add (see FPM-320), the invariant `total_amount = Σ actual_payment_amount` is also guaranteed.

**FPM-220 (R5) — Per-group uniqueness (backend)**: A fund-payment group bundles one or more procedures from the same fund, paid on the same date. There is no strict uniqueness constraint on date and fund — multiple groups can coexist for the same combination (e.g. two transfers received the same day from the same CPAM).

### Group edit (300–350)

**FPM-300 (R6) — Editable fields (frontend + backend)**: The payment date and the procedure list can be edited. The fund associated with the group cannot be changed. The total amount is not editable — it is always recomputed automatically (see FPM-210).

**FPM-300A — Edit refusals, all at once (backend)**: Editing a group is refused when its payment date is missing (a blank date counts as missing), its payment date is not a valid `YYYY-MM-DD` date (read as FPM-200 says), or no procedure is selected. Every reason is given in one answer, each tied to its field, and nothing is written. The fund is not part of an edit (FPM-300).

**FPM-300B — An unchanged edit (backend)**: An edit nothing refuses whose payment date and procedures (as a set, order aside) equal the stored group's is answered unchanged: nothing is written and neither `ProcedureUpdated` nor `FundPaymentGroupUpdated` is published. A month or day of one digit is compared as FPM-200 keeps it.

**FPM-310 (R7) — Removing a procedure (backend)**: When a procedure is removed from the group at validation time, its line is really deleted, its status reverts to `Created`, its actual payment amount (`actual_payment_amount`) and its `fund_reconciliation_date` are cleared, and the group total is recomputed accordingly.

**FPM-320 (R8) — Adding a procedure (backend)**: When a `Created` procedure is added to the group at validation time, its status moves to `Reconciliated` (default), its `fund_reconciliation_date` is set to the group's payment date, its `actual_payment_amount` is set to its procedure amount, and the group total is recomputed accordingly. ⚠️ Letting the user pick the target status (`Reconciliated` or `PartiallyReconciled`) is a future enhancement and is not implemented.

**FPM-330 (R9) — Lock after bank reconciliation (backend)**: A group cannot be edited or deleted if one of its procedures has been reconciled at the bank level (status `FundPayed` or `PartiallyFundPayed`). These statuses are set by the `bank-statement-match` feature (Stage 2 of the lifecycle, see FPM-010). The lock is derived from the group's `BankPayed` status (see FPM-340).

**FPM-340 (R10) — Group status (backend)**: The group has its own status: `Active` (editable) or `BankPayed` (locked). Both bank-reconciliation features (`bank-statement-auto-match` and `bank-statement-manual-match`) move the group to `BankPayed` when a transfer is created, and back to `Active` if it is deleted. The group read (`read_all_fund_payment_groups`) also recomputes `is_locked` from the procedures' statuses to guarantee consistency.

**FPM-350 (R18) — Visual feedback for locked state (frontend)**: A locked group is signaled in the list by a 🔒 icon next to the fund name and a reduced opacity on the row. The edit and delete buttons are visually disabled (reduced opacity, forbidden cursor).

**FPM-360 — Care period in list (frontend)**: In the fund-payment groups list, the date column displays the **care period range** computed from the linked procedures: `start = min(procedure_date)`, `end = max(procedure_date)` across the group's `FundPaymentLine`s. When start and end are equal (single-procedure group or all procedures on the same day), only one date is shown. The group's `payment_date` (the fund-document date) remains stored in the domain, editable in the modal, and the underlying sort key for the column — it is not rendered in the list cell.

### Group deletion (400–410)

**FPM-400 (R11) — Deletion with reset (backend)**: Deleting a group really deletes it and its lines, and resets all associated procedures to their initial state: their status reverts to `Created`, the `fund_reconciliation_date` and the actual payment amount are cleared. Deletion is blocked if the group is locked (see FPM-330).

**FPM-401 — Deleted groups removed on upgrade (backend)**: A group deleted before FPM-400 took effect is deleted once, on upgrade, unless a `FundPaymentLine`, a `BankTransferLink` or a `ProcedureRefund` still refers to it. Such a group is kept and listed again, with the status it had stored (owner, 2026-11-01, #579).

**FPM-410 (R12) — Confirmation required (frontend)**: Deleting a fund-payment group requires explicit user confirmation before being executed.

### Navigation and UX (500–560)

**FPM-500 (R13) — Monthly filtering (frontend)**: In the procedure picker, procedures can be filtered by month and year to make selection easier in long lists.

**FPM-510 (R14) — Procedure picker layout (frontend)**: At creation, selected procedures are pinned to the top of the list. On edit, the modal shows only the procedures already in the group (removable by unchecking). An "Add procedures" button opens a dedicated picker (see FPM-550) to add new procedures.

**FPM-520 (R15) — Selection summary (frontend)**: While selecting procedures, a summary displays in real time the number of selected procedures and the corresponding total amount.

**FPM-530 (R16) — Double-click to edit (frontend)**: A double-click on a row in the groups list opens the edit form for the corresponding group.

**FPM-540 (R17) — Search in the list (frontend)**: The fund-payment groups list can be filtered by fund name, by payment date (the stored fund-document date), or by any date inside the displayed care period range (FPM-360).

**FPM-550 (R19) — Adding procedures during edit (frontend + backend)**: In the edit modal, an "Add procedures" button opens a modal picker showing all `Created` procedures from the same fund whose `procedure_date` is less than or equal to the group's payment date. Procedures already in the group are excluded. Selection has the same effects as at creation (see FPM-320): status `Reconciliated`, `fund_reconciliation_date` and `actual_payment_amount` populated, total recomputed.

**FPM-560 (R20) — Persistent summary in the edit modal (frontend)**: The edit modal permanently displays a summary bar showing the number of selected procedures and the corresponding total amount (sum of the `procedure_amount` of the selected procedures). This summary is updated in real time on every add or remove.

---

## Examples

Each example is a use case: what the user does, then what the backend answers.

| ID        | Use case                                                                                                                                               | Result                                                                                                   |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------- |
| FPM-200a  | 1. The user chooses CPAM Paris, 20/11/2026 and two procedures.<br>2. The user sets the fund back to « Sélectionner une caisse ».<br>3. The user saves. | Refused: « La caisse est obligatoire » under the fund; no payment is created.                            |
| FPM-200b  | The user saves the add panel with nothing filled.                                                                                                      | Refused: three messages at once, under the fund, the date and the procedures; nothing is created.        |
| FPM-200c  | 1. The user chooses CPAM Paris, 20/11/2026 and two procedures.<br>2. The user clears the date.<br>3. The user saves.                                   | Refused: « La date de paiement est obligatoire » under the date.                                         |
| FPM-200d  | 1. The user types 31/02/2026, a day February does not have, as the payment date.<br>2. The user saves.                                                 | Refused: « Cette date n'existe pas. » under the date; nothing is created.                                |
| FPM-300Aa | 1. The user opens a CPAM payment.<br>2. The user clears its date.<br>3. The user updates.                                                              | Refused: « La date de paiement est obligatoire » under the date; the payment stays as it was.            |
| FPM-300Ab | 1. The user opens a CPAM payment.<br>2. The user unticks both its procedures.<br>3. The user updates.                                                  | Refused: « Veuillez sélectionner au moins un acte » under the list; both procedures stay in the payment. |
| FPM-300Ba | 1. The user opens a CPAM payment.<br>2. The user changes nothing.<br>3. The user updates.                                                              | Answered unchanged: nothing is saved; the window closes with no message.                                 |
| FPM-300Bb | 1. The user opens a CPAM payment.<br>2. The user unticks a procedure.<br>3. The user ticks it again.<br>4. The user updates.                           | Answered unchanged: nothing is saved; the window closes with no message.                                 |

---

## Workflow

### Creation

```
[User selects a fund and a date]
          │
          ▼
[Open the procedure picker]
  → Load available procedures (Created status, same fund)
  → Filter by month/year if needed
  → User selection (with real-time summary)
          │
          ▼
[Group creation (backend)]
  → Refused, every reason at once: fund, date, at least one procedure (FPM-200)
  → Compute total amount (sum of procedures)
  → Persist group and lines
  → Added procedures → status Reconciliated + fund_reconciliation_date + actual_payment_amount
          │
          ▼
[Refresh groups list]
```

### Edit

```
[User opens the form (double-click or button)]
  → Lock check: if any procedure is FundPayed/PartiallyFundPayed → inaccessible
          │
          ▼
[Load picker]
  → Current procedures (Reconciliated/PartiallyReconciled) — preselected, removable
  → Available procedures (Created, same fund) — addable
          │
          ▼
[User edits the date and/or the procedure list]
          │
          ▼
[Validation (backend)]
  → Refused, every reason at once: date, at least one procedure (FPM-300A)
  → Same date and procedures → unchanged, nothing written (FPM-300B)
  → Removed procedures → status Created, actual_payment_amount and fund_reconciliation_date cleared
  → Added procedures → status Reconciliated (see FPM-320), fund_reconciliation_date and actual_payment_amount set
  → Total recomputed (sum of remaining + added procedures)
          │
          ▼
[Refresh groups list]
```

### Deletion

```
[User clicks delete]
  → Lock check: if any procedure is FundPayed/PartiallyFundPayed → inaccessible
          │
          ▼
[Explicit confirmation required]
          │
          ▼
[Deletion (backend)]
  → All procedures in the group → status Created, actual_payment_amount and fund_reconciliation_date cleared
  → Delete group and its lines
          │
          ▼
[Refresh groups list]
```

---

## Open Questions

- [ ] A procedure repeated in a creation or edit selection: counted once, or refused? Neither is judged today (#548).
- [ ] At creation, do the field refusals (FPM-200) come before or after an ineligible procedure (FPM-100, FPM-110)? The latter is not judged today (#548).
