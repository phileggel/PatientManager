# Business Rules — Procedure Orchestration (PRO)

## Context

Practitioners record medical procedures, one per service rendered to a patient, and edit or
delete them while no payment ties them. The use case orchestrates the `patient`, `fund` and
`procedure` contexts: reference checks, payment status inference, and the patients' tracking
fields as side effects. The screens are described by their validated mocks
(`docs/workflow.md` § Design).

---

## Entity Definition

### Procedure

A healthcare procedure rendered to one patient, with its billing and payment state.

| Field                      | Business meaning                                                   |
| -------------------------- | ------------------------------------------------------------------ |
| `patient_id`               | The patient the procedure was rendered to                          |
| `fund_id`                  | The fund that pays it, if any; none for a patient's direct payment |
| `procedure_type_id`        | What kind of procedure it is                                       |
| `procedure_date`           | When it was rendered                                               |
| `billed_amount`            | What was invoiced to the fund or patient                           |
| `paid_amount`              | What was actually received; may differ from `billed_amount`        |
| `payment_method`           | How it was paid                                                    |
| `fund_reconciliation_date` | When a fund's payment statement matched it (stage 1)               |
| `confirmed_payment_date`   | When its payment reached the bank (stage 2)                        |
| `payment_status`           | Where it stands in its payment lifecycle (§ Status lifecycle)      |
| `written_off_on`           | The day its awaited amount was written off, if it was (PRO-340)    |

---

## Business Rules

### Creation and validation

**PRO-200 (R13) — Mandatory-field validation (backend)**: A procedure requires a non-empty `patient_id`,
`procedure_type_id`, and `procedure_date`. Both date fields (`procedure_date`,
`confirmed_payment_date`) must be in ISO 8601 format (YYYY-MM-DD); a malformed one is
refused with a specific error. `fund_id` is optional.

**PRO-125 — Required fields refused at once (backend)**: Creating a single procedure, or editing one, whose patient, procedure type or date is empty (a blank value counts as empty), or whose date is not a valid YYYY-MM-DD date, is refused naming every such field at once, one reason per field (an empty date and a malformed date are two different reasons); nothing is saved. Batch creation (PRO-300) is not covered.

**PRO-210 (R14) — Reference existence at creation (backend)**: Before anything is saved, the
creation checks that `patient_id` and `procedure_type_id` reference existing entities. If
`fund_id` is provided, the fund must also exist. Any missing reference refuses the creation
with a specific error.

**PRO-220 (R15) — Payment-method inference at creation (backend)**: At creation or import only, `payment_method` is determined from the raw data. A single creation carries neither a payment method nor a confirmed payment date — the method is therefore always `None` and the initial status always `Created` (see PRO-230). At Excel import, the codes from column `T` are translated: code `"ES"` → `Cash`; code `"CH"` → `Check`; date present + any other code or absent → `BankTransfer`. After creation, `payment_method` is changed by the reconciliation use cases (see their specs).

**PRO-230 (R16) — Initial status determination (backend)**: The status is computed at creation,
never taken as sent. A procedure is "paid" if (`confirmed_payment_date`
is present AND `paid_amount > 0`) OR (`paid_amount >= billed_amount`).
Unpaid → `Created`. Paid + (ES/CH method OR no fund) → `ImportDirectlyPaid`. Paid +
non-ES/CH method + fund present → `ImportFundPaid`. `None` is never assigned at creation. A single creation publishes `ProcedureUpdated`; a batch follows PRO-300.

**PRO-240 (R17) — Awaited amount ignored (backend)**: An imported row's awaited amount is ignored and
never stored.

**PRO-300 (R23) — Batch creation: single transaction and at most one event (backend)**: A
batch of procedures (the Excel import, EXI-175) is persisted in a single transaction and
raises at most one `ProcedureUpdated` event, regardless of batch size (EXI-177).

### Edit

**PRO-250 (R18) — Updates without re-inference (backend)**: An edit takes every procedure field (`patient_id`, `fund_id`, `procedure_type_id`, `procedure_date`, `billed_amount`, `payment_method`, `fund_reconciliation_date`, `confirmed_payment_date`, `paid_amount`, `payment_status`) as sent, without re-inference, within PRO-190's restriction; `written_off_on` is not among them (PRO-342B). References are checked as PRO-251 says.

**PRO-190 (R26) — A paid procedure changes its type only (backend)**: An edit of a procedure whose stored status is blocking (PRO-030A) that changes anything but its procedure type is refused with a specific error, and nothing is saved; an `Overpaid` procedure's type change reaches its refund (REF-170). A procedure in `OverpaymentRefund` status follows REF-200 (owner, 2026-11-14, #646).

**PRO-251 — References checked on edit (backend)**: An edit that changes the patient, the procedure type or the fund to one that does not exist is refused, naming the first one found in the order patient, procedure type, fund; nothing is saved. A reference the edit keeps stays valid (owner, 2026-10-18: the backend judges what it receives, whoever sends it); a procedure type, a fund or a patient in use cannot be deleted (R24 of the procedure-type spec, PRO-291, PRO-296).

**PRO-252 — Unknown procedure (backend)**: An edit of a procedure that does not exist is refused; nothing is saved.

**PRO-255 — An edit that changes nothing (backend)**: An edit whose values, as the domain reads them, all equal the stored procedure's saves nothing, publishes no `ProcedureUpdated` event, and is reported as unchanged; any other edit is saved, publishes `ProcedureUpdated`, and is reported with the saved procedure.

**PRO-256 — Order of refusals (backend)**: On an edit, PRO-125 is checked first, then PRO-252, then PRO-251; PRO-255 applies only to an edit none of them refuses. On a creation, PRO-125 is checked before PRO-210.

### Deletion

**PRO-030 (R5) — Deletion (backend)**: Deleting a procedure nothing ties removes it and is signaled through the `ProcedureUpdated` event.

**PRO-030A — A paid procedure is kept (backend)**: Deleting a procedure in a blocking status — `Reconciled`, `PartiallyReconciled`, `FundPaid`, `PartiallyFundPaid`, `DirectlyPaid`, `Overpaid` (see REF-220) or `OverpaymentRefund` (see REF-230) — is refused with a specific error, and nothing changes. To delete it, its payment is removed first.

**PRO-030B — A procedure a payment record names is kept (backend)**: Whatever its status, deleting a procedure that a fund payment line, a bank entry or a refund record still refers to is refused with a specific error, and nothing changes.

**PRO-030C — An unknown procedure (backend)**: Deleting a procedure that does not exist, an already deleted one included, is refused with a specific error, and nothing changes.

**PRO-031 — Deleted procedures removed on upgrade (backend)**: Procedures deleted before deletion was real, hidden but kept, are removed when the application is upgraded, unless a fund payment line, a bank entry or a refund record still refers to one (PRO-032). The upgrade does not recompute the patients' tracking fields (owner, 2026-11-01, #579).

**PRO-032 — A deleted procedure still referred to comes back (backend)**: A procedure PRO-031 keeps, because a payment record still refers to it, is listed again as it was stored: its status, its patient, its type and its fund (owner, 2026-11-01, #579).

### Patient tracking

**PRO-260 (R19) — Patient tracking on creation (backend)**: A successful creation (single or batch) also updates the patient's tracking (written together: PRO-260A; a batch, EXI-175): if
`procedure_date > patient.latest_date` (or `latest_date` is null), the patient's tracking
fields are updated: `latest_date`, `latest_procedure_type`, `latest_fund`,
`latest_procedure_amount`. In batch mode, the most recent procedure of the batch is
identified per patient and a single update is applied per patient. If the new procedure has
no fund (a direct-payment procedure), `latest_fund` is cleared. A single creation that updates them raises the `PatientUpdated` event; a batch raises it at most once, as EXI-177 says (#606).

**PRO-260A — A creation and its tracking are written together (backend)**: A single creation writes the procedure and PRO-260's tracking update together: a failed update leaves no procedure, rejects the creation with an error and raises neither `ProcedureUpdated` nor `PatientUpdated` (#705).

**PRO-270 (R20) — Patient tracking on deletion (backend)**: A deletion also updates the patient's tracking (written together, PRO-270A): the patient's four tracking fields follow their most recent remaining procedure; with none left, they are cleared. Every deletion that recomputes them raises the `PatientUpdated` event (#606); the procedures of a month an import replaces (EXI-170) follow EXI-175 and EXI-177 instead, their patients' tracking following the imported procedures only (EXI-190).

**PRO-270A — A deletion and its tracking are written together (backend)**: A deletion and PRO-270's tracking update are written together: a failed update leaves the procedure stored, rejects the deletion with an error and raises neither `ProcedureUpdated` nor `PatientUpdated` (#705).

**PRO-280 (R21) — Cascading clear on procedure-type deletion (backend)**: When a procedure type is deleted,
any patient whose `latest_procedure_type` references this type has
`latest_procedure_type` and `latest_date` cleared.

**PRO-290 (R22) — Cascading clear on fund deletion (backend)**: When a fund is deleted, any patient whose
`latest_fund` references this fund has `latest_fund` cleared.

### Funds and patients in use

**PRO-291 — A fund in use is kept (backend)**: Deleting a fund that procedures or fund payment groups still use is refused with a specific error carrying the number of each; nothing changes (owner, 2026-11-01, #579). A procedure or a fund payment recorded at the same moment as the deletion still keeps the fund, with the same refusal.

**PRO-292 — An unused fund is removed (backend)**: Deleting a fund nothing uses removes it, atomically with PRO-290, and is signaled through the `FundUpdated` event; its identifier can be used again. Its bank statement labels stay and are treated as unknown (BAS-041D) (owner, 2026-11-08, #590).

**PRO-293 — An unknown fund (backend)**: Deleting a fund that does not exist changes no data and is not an error; the `FundUpdated` event is still raised.

**PRO-294 — Deleted funds removed on upgrade (backend)**: Funds deleted before deletion was real, hidden but kept, are removed when the application is upgraded, once the deleted procedures (PRO-031) and fund payment groups (FPM-401) are removed; the patients' defaults naming them are cleared as PRO-290 says, and their bank statement labels are treated as unknown (BAS-041D). A fund a procedure or a fund payment group still uses is kept (PRO-295) (owner, 2026-11-01, #579).

**PRO-295 — A deleted fund still used comes back (backend)**: A fund PRO-294 keeps is listed again as it was stored, except that an identifier another fund holds becomes `{identifier} (restauré {first 8 characters of its id})`, stored as data, never translated, so identifiers stay unique (owner, 2026-11-01, #579: the real database held none).

**PRO-296 — A patient with procedures is kept (backend)**: Deleting a patient that procedures name, whatever their payment status, is refused with a specific error carrying the number of those procedures; nothing changes, so a paid procedure never goes with its patient. A procedure recorded at the same moment as the deletion still keeps the patient, with the same refusal (owner, 2026-11-01, #579).

**PRO-297 — A patient without procedures is removed (backend)**: Deleting a patient no procedure names removes it, its name and SSN included, together with its duplicate dismissals (PDU-030), atomically, and is signaled through the `PatientUpdated` event (#591).

**PRO-298 — An unknown patient (backend)**: Deleting a patient that does not exist changes no data and is not an error; the `PatientUpdated` event is still raised.

**PRO-299 — Deleted patients removed on upgrade (backend)**: Patients deleted before deletion was real, hidden but kept, are removed with their duplicate dismissals when the application is upgraded, once the deleted procedures are removed (PRO-031). A patient a procedure still names comes back as it was stored (owner, 2026-11-01, #579: the real database held none).

### Listing, statistics and overdue

**PRO-170 (R24) — Default order (backend)**: The procedures are listed by procedure date, ascending.

**PRO-060 (R7) — Statistics (backend)**: The statistics of a set of procedures are: the number of distinct patients, the number of procedures, the billed total (Σ `billed_amount`), the received total (Σ `paid_amount`) and the awaited total (Σ `max(0, billed_amount − paid_amount)` per procedure, a written-off procedure counting 0, PRO-340).

**PRO-310 — Overdue (backend)**: A procedure is **overdue** when its `payment_status` is `Created` **and** its `procedure_date` is strictly earlier than the **reconciliation high-water mark** — the most recent `procedure_date` among all fund-reconciled procedures (`Reconciled`, `PartiallyReconciled`, `FundPaid`, `PartiallyFundPaid`, `ImportFundPaid`). The high-water mark is **global**: it is never scoped by patient or fund, and direct payments (`DirectlyPaid`, `ImportDirectlyPaid`) never contribute to it. Overdue is derived, never stored, and is not a `ProcedureStatus`: the procedure stays `Created` for every other purpose (reconciliation eligibility, deletion, editing). When no fund-reconciled procedure exists, nothing is overdue. A written-off procedure is never overdue (PRO-340). A reverted reconciliation lowers the mark and the overdue set follows. `Overpaid` and `OverpaymentRefund` are deliberately excluded from the contributors — the former is a rare terminal overpayment end-state, the latter a synthetic mirror procedure, so neither defines the normal fund-payment frontier.

**PRO-330 — The unpaid procedures of a period (backend)**: The unpaid procedures from one month to another are those whose `procedure_date` falls from the first day of the first month to the last day of the last month, both included, whose status is `None`, `Created`, `PartiallyReconciled`, `PartiallyFundPaid` (owner, 2026-11-01, #494), `ImportFundPaid` or `ImportDirectlyPaid` (owner, 2026-12-12, #858), whose awaited amount (PRO-331) is above 0 (owner, 2026-11-29, #494), and that is not written off (PRO-340). They are listed in PRO-170's order.

**PRO-331 — The awaited amount of a procedure (backend)**: A procedure's awaited amount is `max(0, billed_amount − paid_amount)`, a missing paid amount counting 0, as PRO-060 sums it. It is derived, never stored. Each unpaid procedure is read with it.

**PRO-332 — Who is awaited (backend)**: Each unpaid procedure is read with who is awaited for it: its fund when it has one, also when the fund has paid part of it (owner, 2026-11-28, #494); the patient when it has none. It is derived, never stored.

**PRO-333 — A reversed period (backend)**: Reading the unpaid procedures of a period whose first month comes after its last, or that names a month that is not a valid `YYYY-MM` month, is refused with a specific error.

### Written off

**PRO-340 — Writing off a procedure (backend)**: A procedure whose status PRO-330 counts as unpaid and whose awaited amount (PRO-331) is above 0 can be written off, whatever its date: the user accepts to lose what it still awaits. Its `written_off_on` becomes today; its status, its amounts and its other fields do not change, and the change is signaled through the `ProcedureUpdated` event (owner, 2026-11-01, #597).

**PRO-340A — A write-off refused (backend)**: Writing off a procedure that does not exist, that is already written off, whose status PRO-330 does not count as unpaid, or that awaits nothing, is refused with a specific error, and nothing changes.

**PRO-341 — Undoing a write-off (backend)**: A write-off can be undone at any time: `written_off_on` is cleared, the procedure counts again in PRO-060's awaited total, PRO-310 and PRO-330 as its current state says, and the change is signaled through the `ProcedureUpdated` event.

**PRO-341A — An undo refused (backend)**: Undoing the write-off of a procedure that does not exist or is not written off is refused with a specific error, and nothing changes.

**PRO-342 — What a write-off keeps (backend)**: A written-off procedure still counts in the number of patients and of procedures, the billed total and the received total (PRO-060).

**PRO-342A — A written-off procedure otherwise unchanged (backend)**: A write-off blocks no other action, except importing its month again (EXI-162): a written-off procedure is matched to a fund payment or a direct payment, edited (PRO-250) and deleted (PRO-030) as it would be without it.

**PRO-342B — An edit keeps the write-off (backend)**: An edit never sets a write-off; one that leaves the procedure unpaid by PRO-330's statuses and awaiting more than 0 keeps it, a higher amount making the loss bigger (owner, 2026-12-12, #597).

**PRO-343 — A write-off that no longer holds (backend)**: When a payment, a payment's removal or an edit leaves a written-off procedure in a status PRO-330 does not count as unpaid, or awaiting nothing, its write-off is cleared in the same change.

**PRO-343B — A partial payment keeps the write-off (backend)**: A payment or a payment's removal that leaves a written-off procedure in a status PRO-330 counts as unpaid, still awaiting more than 0, keeps its write-off; what it still awaits is then what is lost (owner, 2026-12-12, #597).

**PRO-343A — A cleared write-off stays cleared (backend)**: A write-off cleared by PRO-343 does not come back when the payment that cleared it is removed; the procedure is unpaid again.

**PRO-344 — Listing the written-off procedures (backend)**: The written-off procedures are listed together, whatever their date (owner, 2026-12-11, #597), in PRO-170's order.

---

## Status lifecycle

This feature sets a procedure's **initial** status; the transitions after it are managed by other features.

> **`Overdue` is not part of this lifecycle.** It is derived over `Created` (PRO-310), not a persisted status.
>
> **A write-off is not part of this lifecycle either.** It is a date beside the status (PRO-340).
>
> **`None`** is the default initial value of the domain model. It is never assigned at creation (PRO-230 — the minimum assigned is `Created`). It can appear on legacy data predating the status lifecycle; a `None` procedure can be deleted and edited.

### Statuses created by this feature

| Initial status       | Condition                                       | Trigger                         |
| -------------------- | ----------------------------------------------- | ------------------------------- |
| `Created`            | Procedure with no confirmed payment             | Single creation or Excel import |
| `ImportDirectlyPaid` | Confirmed payment + ES/CH method or no fund     | Excel import only               |
| `ImportFundPaid`     | Confirmed payment + other method + fund present | Excel import only               |

### Transitions handled by other features

| From                             | To                                            | Owner feature                                                              |
| -------------------------------- | --------------------------------------------- | -------------------------------------------------------------------------- |
| `Created`                        | `Reconciled` / `PartiallyReconciled`          | fund-payment-auto-match, fund-payment-manual-match                         |
| `Created`                        | `DirectlyPaid`                                | bank-statement-manual-match                                                |
| `Created`                        | `FundPaid` (no bordereau)                     | bank-statement-auto-match (BAS-115), bank-statement-manual-match (BSM-051) |
| `Reconciled`                     | `FundPaid`                                    | bank-statement-auto-match, bank-statement-manual-match                     |
| `PartiallyReconciled`            | `PartiallyFundPaid`                           | bank-statement-auto-match, bank-statement-manual-match                     |
| `FundPaid`                       | → `Reconciled` (rollback)                     | Transfer deletion — bank-statement-manual-match (R8)                       |
| `PartiallyFundPaid`              | → `PartiallyReconciled` (rollback)            | Transfer deletion — bank-statement-manual-match (R8)                       |
| `DirectlyPaid`                   | → `Created` (rollback)                        | Direct-payment deletion — bank-statement-manual-match (R16)                |
| `FundPaid` / `PartiallyFundPaid` | `Overpaid`                                    | Refund recording — overpayment (REF-160)                                   |
| `Overpaid`                       | → `FundPaid` / `PartiallyFundPaid` (rollback) | Refund cancellation — overpayment (REF-210)                                |

### Allowed actions per status (this feature)

| Status                | Deletion               | Edit                                               |
| --------------------- | ---------------------- | -------------------------------------------------- |
| `None`                | yes                    | yes                                                |
| `Created`             | yes                    | yes                                                |
| `ImportDirectlyPaid`  | yes                    | yes                                                |
| `ImportFundPaid`      | yes                    | yes                                                |
| `DirectlyPaid`        | no — blocked           | procedure type only (PRO-190)                      |
| `Reconciled`          | no — blocked           | procedure type only (PRO-190)                      |
| `PartiallyReconciled` | no — blocked           | procedure type only (PRO-190)                      |
| `FundPaid`            | no — blocked           | procedure type only (PRO-190)                      |
| `PartiallyFundPaid`   | no — blocked           | procedure type only (PRO-190)                      |
| `Overpaid`            | no — blocked (REF-220) | procedure type only, reaching the refund (REF-170) |
| `OverpaymentRefund`   | no — blocked (REF-230) | no (REF-200)                                       |

Whatever the status, a deletion is refused while a fund payment line, a bank entry or a refund record still refers to the procedure (PRO-030B).

---

## Scenarios

| ID     | Scenario                                                                                                                                                                                                                                                                  | What the owner sees                                                                                                                                                                                                                            | Rules                               |
| ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| PRO-S1 | **An import brings a part payment**<br><br>1. The user imports a sheet: Petit Emma, billed 50,00 €, 30,00 € received from « Caisse 931 » on 15/01/2026.<br>2. It also holds Durand Hugo, billed 50,00 €, 50,00 € received.<br>3. The user turns on « Impayés seulement ». | Petit Emma is listed, « Importé (caisse) ».<br>« Reste dû »: 20,00 €.<br>« Attendu de »: « Caisse 931 ».<br>Durand Hugo is not listed.<br>In the whole list, « Passer en perte » is disabled on his procedure.                                 | PRO-330, PRO-331, PRO-332, PRO-340A |
| PRO-S2 | **The remainder is written off, then not**<br><br>1. In the whole list, « En attente » is 95,00 €.<br>2. The user writes off Petit Emma's procedure (PRO-S1).<br>3. The user undoes it.                                                                                   | After step 2: « Passé en perte » beside its status.<br>« En attente »: 75,00 €.<br>« Impayés seulement » no longer lists it.<br>After step 3: « Passé en perte » is gone.<br>« En attente »: 95,00 €.<br>« Impayés seulement » lists it again. | PRO-060, PRO-330, PRO-340, PRO-341  |
| PRO-S3 | **A written-off import is edited**<br><br>1. Petit Emma's procedure (PRO-S1) is « Passé en perte ».<br>2. The user changes its billed amount to 60,00 €.<br>3. The user changes it to 30,00 €.                                                                            | After step 2: « Passé en perte » stays.<br>After step 3: « Passé en perte » is gone.                                                                                                                                                           | PRO-342B, PRO-343                   |
| PRO-S4 | **A cheque covers only a part**<br><br>1. The user imports a sheet: Martin Lucie, « Caisse 931 », billed 50,00 €, 20,00 € received by cheque on 15/01/2026.<br>2. The user turns on « Impayés seulement ».                                                                | Martin Lucie is listed, « Importé (direct) ».<br>« Reste dû »: 30,00 €.<br>« Attendu de »: « Caisse 931 ».                                                                                                                                     | PRO-330, PRO-332                    |

---

## Examples

Each example is a use case: what the user does, then what the user sees.

| ID        | Use case                                                                         | Result                                                 |
| --------- | -------------------------------------------------------------------------------- | ------------------------------------------------------ |
| PRO-340a  | 1. Martin Lucie's procedure awaits 45,00 €.<br>2. The user writes it off.        | « Passé en perte » beside its status.                  |
| PRO-060a  | 1. « En attente »: 95,00 €.<br>2. 45,00 € are written off.                       | « En attente »: 50,00 €.                               |
| PRO-310a  | 1. Martin Lucie's procedure is overdue.<br>2. The user writes it off.            | The row loses its overdue colour.                      |
| PRO-330a  | 1. A written-off procedure.<br>2. The user turns on « Impayés seulement ».       | The procedure is not listed.                           |
| PRO-340Aa | 1. Petit Emma's procedure awaits nothing.<br>2. The user looks at it.            | « Passer en perte » is disabled.                       |
| PRO-341a  | 1. Durand Hugo's written-off procedure awaits 30,00 €.<br>2. The user undoes it. | « Passé en perte » gone; « En attente » +30,00 €.      |
| PRO-342a  | 1. Four procedures; one awaits 45,00 €.<br>2. The user writes it off.            | The count stays 4; « Effectué » is unchanged.          |
| PRO-342Aa | 1. A written-off « Créé » procedure.<br>2. The user deletes it.                  | It is deleted, its write-off with it.                  |
| PRO-342Ba | 1. A written-off procedure.<br>2. The user edits its date.                       | « Passé en perte » stays.                              |
| PRO-343a  | 1. A written-off procedure.<br>2. A validated statement pays it in full.         | « Rapproché »; « Passé en perte » is gone.             |
| PRO-343b  | 1. Written off, billed 45,00 €.<br>2. Billed edited to 0,00 €.                   | « Passé en perte » is gone.                            |
| PRO-343Ba | 1. Written off, awaiting 45,00 €.<br>2. The user disputes it at 20,00 €.         | « Passé en perte » stays; « Reçu » +20,00 €.           |
| PRO-343Bb | 1. Written off, « Partiellement réglé ».<br>2. The user deletes its transfer.    | « Partiellement rapproché »; « Passé en perte » stays. |
| PRO-343Aa | 1. A statement cleared a write-off.<br>2. The user removes that payment.         | « Créé »; « Passé en perte » does not come back.       |
| PRO-344a  | 1. June and September written-off procedures.<br>2. « Passés en perte » on.      | Both are listed, whatever the month shown.             |

## Open Questions

- [ ] PRO-060, PRO-330, PRO-331, PRO-340: the code counts a procedure with a paid status but no `paid_amount` as received in full, while PRO-331 counts it as 0 received; an imported one would be listed as unpaid, and could be written off, for its whole billed amount — #379, with the owner.
- [ ] PRO-060, PRO-340A, PRO-343: an `Overpaid` procedure paid less than billed counts in the awaited total but cannot be written off, and recording its refund clears a write-off it had — #379, with the owner.
- [ ] PRO-230: the code has a positive-billed-amount guard the rule does not state — #379, with the owner.
- [ ] PRO-250: an edit takes `payment_status` and the payment fields as sent, so it can move a procedure that is not blocked to any status, past the transitions other features own — #379, with the owner.
- [ ] `billed_amount`: whether zero or a negative amount is refused, at creation and on edit (the code checks neither).
- [ ] Patient tracking on edit: an edit that changes the date, patient, type, fund or amount moves no tracking field today (PRO-260, PRO-270 cover creation and deletion).
- [ ] PRO-256: where PRO-190's refusal sits in the order — #379.
- [ ] PRO-170: the order of procedures of the same date — #427.
- [ ] PRO-260, PRO-270: whether a refund procedure's creation (REF-090) and cancellation (REF-210) move the patient's tracking fields; today neither does.
- [ ] PRO-060: which set of procedures the statistics take — decided with #427's API shape (owner, 2026-11-14).
