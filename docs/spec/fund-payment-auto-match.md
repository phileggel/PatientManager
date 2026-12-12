# Business Rules — Automatic Reconciliation via PDF Import (FPA)

## Context

A practitioner receives payment statements (PDF) from health-insurance funds (CPAM, etc.). These statements list reimbursed procedures. This feature **automatically reconciles** these PDF lines against procedures stored in the database, then creates the corresponding fund-payment groups.

This document covers exclusively the **automatic flow**: PDF parsing, matching algorithm, corrections, and group creation.

---

## Business Rules

### Procedure eligibility for reconciliation (010–050)

**FPA-010 (R1) — Eligible procedures (backend)**: Only procedures in a non-final status are candidates for reconciliation (`None`, `Created`, `PartiallyReconciled`, `Reconciliated`). Already-paid procedures (`DirectlyPayed`, `FundPayed`, `PartiallyFundPayed`, `ImportDirectlyPayed`, `ImportFundPayed`) are excluded from the matching pool.

**FPA-020 (R2) — PDF total validation (backend)**: At parsing time, the sum of the amounts of all lines in a PDF group is compared with the total amount declared by the fund. If the two do not match, the group is made known as not matching with the result, with its stated total and the sum of its lines, and the report lists it (`fund-payment-report` FPR-060); nothing of it is recorded. This validation is informational — it does not block reconciliation (owner, 2026-11-22, #662).

**FPA-025 — Inverted period dates (backend)**: When a PDF line carries a period (`du <date> au <date>`) and the parsed start date is later than the end date, the parser silently swaps the two dates so the line is matched against the chronologically-forward range. Fund payments cover past procedures, so an inverted period is treated as a PDF typo, not a meaningful instruction. Format-agnostic: applies to both short (`DD/MM`) and full (`DD/MM/YYYY`) forms because the comparison runs on parsed `NaiveDate` values. A `tracing::warn!` entry is emitted at parse time so the inversion can be audited from backend logs.

**FPA-020A — A group left out is compared too (backend)**: A group left out (FPA-070) is compared as FPA-020 says; when its total does not match, it is listed both as left out (FPR-050) and as not matching (FPR-060) (owner, 2026-11-22, #662).

**FPA-030 (R28) — Unparsed lines (backend)**: Some PDF lines may not be recognized by the parser (unexpected format, comment lines, etc.). They are excluded from reconciliation. The number of unparsed lines and up to five of them as samples are made known with the result, and the report lists them (`fund-payment-report` FPR-062) (owner, 2026-11-22, #662).

**FPA-040 (R29) — Negative-amount refunds (backend)**: The fund may emit lines with a negative amount (e.g. `-76,80 €`) to flag a refund. These lines are parsed normally and treated as a `NotFoundIssue` (no procedure in the database can match a negative amount). The user creates the procedure via the usual action (`CreateProcedure`) or via the global auto-correction. The creation follows the same behaviour as FPA-250: the procedure is added to the fund payment group and ends up `Reconciliated` after confirmation. The only distinction is that the `billed_amount` is negative. This holds when the stated total of the line's group is positive; a group whose stated total is not positive is left out (FPA-070).

**FPA-050 (R3) — PDF duplicate detection (backend)**: When fund-payment groups are created, the system checks whether a group with the same (fund, date, total amount) already exists. If all candidates are duplicates, the processing is rejected entirely — the PDF was likely already imported.

### Documents rejected before reconciliation (060–065)

**FPA-060 — A PDF with no text is rejected (backend + frontend)**: A PDF that opens but whose extracted text is empty, or holds nothing but whitespace and page breaks — a scan, or a document printed to PDF with its letters drawn as shapes — is rejected when its text is extracted. The modal shows, in place of the results, a message saying that the PDF holds no readable text and to download the original statement from the fund's website; the user closes the modal to select another file.

**FPA-065 — A PDF with no PDF line is rejected (backend + frontend)**: A PDF whose text yields no PDF line at all — nothing was recognised, every line was unparsed (FPA-030), or a group was recognised with no line in it — is rejected before matching. The modal shows, in place of the results, the message that there is no fund-payment group to process; no anomaly is shown, nothing can be validated, and neither the count nor the samples of unparsed lines (FPA-030) are shown. The user closes the modal to select another file.

### Groups left out of the import (070–075)

**FPA-070 — A group whose stated total is not positive is left out (backend)**: A PDF group whose stated total — the total amount declared by the fund (FPA-020) — is zero or negative is left out before matching: the fund takes money back, or a payment is exactly offset. None of its PDF lines is matched, shown as an anomaly or corrected, and no fund-payment group is created for it. Each group left out is made known with its fund label, its payment date and its stated total, in the order of the PDF. The other groups are reconciled as usual. The procedures its lines refer to are not touched: they keep their status, and when a validation follows they appear in the unreconciled-procedures report (FPA-500) like any other — the lines of a group left out count toward that report's date range.

**FPA-071 — The groups left out are named (frontend)**: Above the anomalies, the modal names each group left out — fund label, payment date, stated total, in the order of the PDF — and says that their amounts are to be noted, because the import does not record them. The notice stays until the validation; the report that follows lists the same groups (FPR-050); the notice is not shown when the PDF is found already imported (FPA-050).

**FPA-072 — A PDF with no group left to reconcile (backend + frontend)**: When groups were left out and nothing remains to reconcile — every group is left out, or the others hold no PDF line — the modal shows the notice of FPA-071 alone: no anomaly, nothing can be validated, and the user closes the modal to select another file. This takes precedence over FPA-065, which applies only when no group was left out. Such a PDF is never found already imported, since nothing of it is recorded.

**FPA-075 — A validation holding a group whose stated total is not positive is rejected before anything is written (backend)**: A validation that includes a group whose stated total is not positive is rejected, and no correction, procedure, patient, fund or fund-payment group is written. This is a guard of the statement import only: the refund fund-payment group of an overpayment (REF-100) is created by another path.

### A validation is written as a whole (076)

**FPA-076 — A validation is written as a whole, or not at all (backend)**: Everything a validation writes is written together: the corrections of its procedures (date, fund, amount, disputed amount), the procedures and the patients it creates, the SSN it gives a patient, the funds it creates, the fund-payment groups and the reconciliation of their procedures. A validation that is rejected keeps none of it, whatever the reason: a check that fails while the validation is prepared, or a write that fails. When a write fails, the validation is rejected with a database error and the database is as it was before. A rejected validation can be submitted again without creating anything twice.

### Matching algorithm (100–160)

**FPA-100 (R4) — 8-pass algorithm (backend)**: Reconciliation runs in 8 sequential passes, each with different criteria. A PDF line not resolved in pass N is retried in pass N+1:

| Passes | Line type                 | Amount  | Date tolerance           |
| ------ | ------------------------- | ------- | ------------------------ |
| 1–2    | Single procedure / Period | Exact   | Exact                    |
| 3–4    | Single procedure / Period | Closest | Exact                    |
| 5–6    | Single procedure / Period | Exact   | -1 day on the start date |
| 7–8    | Single procedure / Period | Closest | -1 day on the start date |

Odd-numbered passes handle single-date procedures; even-numbered passes handle periods (start date ≠ end date).

**FPA-110 (R5) — Definition of an anomaly (backend)**: An anomaly is a discrepancy between PDF data and the corresponding database data. Three anomaly types are detected:

- **AmountMismatch**: `procedure_amount` in the database ≠ PDF line amount (exact comparison, in thousandths of a euro)
- **FundMismatch**: the fund label in the PDF contains neither the name nor the identifier of the fund associated with the procedure in the database
- **DateMismatch**: the procedure was found only thanks to the -1-day tolerance (passes 5–8) — its date therefore differs from the PDF date

A procedure with none of these anomalies is considered a perfect match.

**FPA-120 (R6) — Perfect match (backend)**: A PDF line is a perfect match (`PerfectSingleMatch`, `PerfectGroupMatch`) if: (1) the sum of the procedure amounts exactly equals the PDF amount, (2) no anomaly is detected (see FPA-110), and (3) **all** of the patient's procedures within the PDF line's own date/period field are covered by the match (single-date line → that exact date; period line → the `du…au` date range on the line). No user action is required.

**FPA-130 (R7) — Single match with anomaly (backend)**: A PDF line matches exactly one procedure but presents one or more anomalies (`SingleMatchIssue`, see FPA-110).

**FPA-140 (R8) — Group match with anomaly (backend + frontend)**: A PDF line matches several procedures (grouped procedures) but presents anomalies (`GroupMatchIssue`, see FPA-110). In the GroupMatch card, each matched procedure displays its `DateMismatch` and `FundMismatch` anomalies as chips. The "Validate distribution" button accepts simultaneously all corrections (amount, date, fund) for all procedures in the group, except as FPA-141C says.

**FPA-141 — A procedure paid less asks for a choice (frontend)**: On a GroupMatch card, the distribution opens at the billed amounts, and each procedure shows its billed amount beside the amount typed for it. While the typed amount is below the billed amount, the card shows the gap and asks the user to choose, for that procedure, to correct or to dispute (« Corrigé » / « Contesté » on screen); nothing is chosen by default, and the typed amount is held without being staged until the choice.

**FPA-141A — Correct or dispute a procedure (frontend)**: Correcting stages an amount correction to the typed amount. Disputing stages a dispute whose paid amount is the typed amount, the billed amount being kept (FPA-210B). A procedure has one or the other, never both (FPA-211).

**FPA-141B — An amount typed after a choice (frontend)**: An amount typed below the billed amount keeps the procedure's choice and changes its corrected or paid amount. An amount at or above the billed amount clears the choice and stages an amount correction, a dispute being below the billed amount (FPA-212).

**FPA-141C — Validate distribution (frontend)**: "Validate distribution" is enabled once the distributed total equals the PDF amount and every procedure paid less has its choice. It stages the group's date and fund corrections and the amount correction of every procedure neither disputed nor corrected yet; it stages no amount correction for a disputed procedure.

**FPA-141D — A disputed procedure counts with its paid amount (frontend)**: In the distributed total, a disputed procedure counts with its paid amount.

**FPA-141E — Un-handling a group (frontend)**: Un-handling the issue (FPA-460) drops its choices, corrections and disputes; the distribution returns to the billed amounts.

**FPA-150 (R9) — Too many matches (backend)**: If more than 8 candidate procedures are found without a clear match, the case is marked `TooManyMatchIssue`. This case is blocking — no automatic correction is possible, manual intervention in the database is required.

**FPA-160 (R10) — Not found (backend)**: No matching procedure found after the 8 passes (`NotFoundIssue`). Nearby candidates are searched and proposed to the user for manual linking (see FPA-240). Candidate procedures are those whose date falls within the window `[PDF_start_date - 1 day, PDF_end_date + 1 day]` — for a single-date line, this is ±1 day. The search has no patient or SSN filter. Excluded: procedures with a status other than `CREATED`, procedures already linked to a fund payment (`fund_payment_line`), and procedures already matched in the current pass.

### Corrections (200–260)

**FPA-200 (R11) — Amount correction (backend)**: The procedure's amount in the database is updated to the PDF amount (`AmountMismatch` → `AutoCorrection::AmountMismatch`).

**FPA-210 (R12) — Amount dispute offered (frontend)**: A SingleMatch card whose PDF amount is below the procedure's billed amount offers to dispute it (« Contester » on screen, a label, not the domain word), the PDF amount becoming the procedure's paid amount.

**FPA-210A — Correct or dispute, not both (frontend)**: A SingleMatch card offers the amount correction, and the dispute when FPA-210 allows it; once either is staged, neither is offered.

**FPA-210B — What a dispute records (backend)**: A dispute records the procedure's paid amount without changing its billed amount (`AutoCorrection::DisputeAmount`); the procedure becomes `PartiallyReconciled`.

**FPA-211 — A dispute and an amount correction on one procedure are rejected (backend)**: A validation holding, for one procedure, both a dispute and an amount correction is rejected with a specific error; nothing is written.

**FPA-212 — A disputed amount is from zero to below the billed amount (backend)**: A validation holding a dispute whose paid amount is below zero, or equal to or above the procedure's billed amount, is rejected with a specific error naming the procedure; nothing is written. A paid amount of zero is a dispute (owner, 2026-10-25, ticket #424).

**FPA-212A — A refused dispute amount is said (frontend)**: When a validation is refused by FPA-212, the screen says that a disputed amount must be below the billed amount and not negative; the staged corrections are kept (FPA-460).

**FPA-220 (R13) — Fund correction (backend)**: The fund associated with the procedure is updated to the PDF fund (`FundMismatch` → `AutoCorrection::FundMismatch`).

**FPA-230 (R14) — Date correction (backend + frontend)**: The backend detects a date discrepancy between the procedure and the PDF line only on a -1-day tolerance (matching passes 5–8). A "Fix date" button is shown in the `SingleMatchCard` among the other anomalies, with no dedicated card.

**FPA-240 (R15) — Manual linking (frontend + backend)**: For a `NotFoundIssue`, the user can link the PDF line to a suggested existing procedure (`AutoCorrection::LinkProcedure`). A procedure can only be linked once. On linking, the patient's SSN is updated to the PDF SSN — the PDF is authoritative for the SSN.

**FPA-250 (R16) — Missing procedure creation (backend)**: For a `NotFoundIssue`, if no existing procedure can be linked, the user can trigger creation of a new procedure from the PDF data (`AutoCorrection::CreateProcedure`). If the patient does not exist (unknown SSN), they are created automatically. The created procedure receives the `import-pdf` type. After the reconciliation is confirmed, the procedure ends up with `Reconciliated` status — it is added to the fund payment group and reconciled atomically as part of the confirmation step, not as a separate action.

**FPA-251 — The split is offered (frontend)**: While a `NotFoundIssue` card is not resolved, it offers "Répartir en plusieurs actes" beside "Créer un nouvel acte"; it opens the split editor in the card, in place of those two actions and of the nearby candidates (FPA-240).

**FPA-252 — The rows of a split (frontend)**: The editor opens with one row, at the line's start date and with no amount; "Ajouter un acte" adds a row with the same defaults below the others; any row can be removed, the last one too (the split then holds no part, FPA-255).

**FPA-252A — The period hint (frontend)**: Above the rows, a hint gives the line's start and end dates, the same date twice for a single-date line.

**FPA-253 — The total of a split (frontend)**: The editor shows the rows' total beside the line's amount, for display only.

**FPA-254 — Checking a split from the card (frontend)**: "Valider la répartition" is enabled whenever no check is running; a click checks the split as FPA-258 says, the rows locked until it answers.

**FPA-254A — A refused split, at its fields (frontend)**: When the check refuses the split, the split's own reason shows under the total and each part's under that row's date or amount. Any other failure of the check shows an error snackbar.

**FPA-254B — Clearing a split's messages (frontend)**: Editing a row's date or amount clears that field's message only; editing any amount also clears the total's; removing a row clears every message.

**FPA-254C — An accepted split (frontend)**: When the check accepts the split, the card is resolved and reads "N actes seront créés" ("1 acte sera créé" for one part), N being its number of parts.

**FPA-254D — Cancelling a split (frontend)**: "Annuler", enabled whenever no check is running, closes the editor and drops its rows.

**FPA-254E — Un-handling a split (frontend)**: Un-handling an accepted split (FPA-460) drops it and returns the card to its actions.

**FPA-255 — A split refused as a whole (backend)**: A split of a `NotFoundIssue` line into procedures is refused when it has no part, or when its parts' amounts do not add up to the line's amount; nothing is created.

**FPA-256 — A part of a split refused (backend)**: A part of a split is refused when its date is empty (a blank one counts as empty), is not a valid YYYY-MM-DD date, or falls outside the line's start → end (that day for a single-date line); or when its amount is missing, zero, or of the opposite sign to the line's amount.

**FPA-257 — One procedure per part (backend)**: At confirmation, an accepted split creates one procedure per part, with the part's date and amount and the line's patient (created if its SSN is unknown, as FPA-250 does), fund and `import-pdf` type; each joins the line's fund payment group and ends `Reconciliated`, as FPA-250 does for one.

**FPA-258 — When a split is checked (backend)**: A split can be checked on its own, before the validation, which writes nothing; it is checked again at confirmation. All refusals are reported together: the split's own (FPA-255) for the split, and each part's (FPA-256) against that part. The line is taken as the import read it; one split of one part, or two parts on the same date, are accepted.

**FPA-260 (R17) — Automatic fund resolution (backend)**: The fund label in the PDF (e.g. "CPAM n° 931") is automatically resolved to an existing fund by extracting the numeric identifier. If the fund does not exist in the database, it is created automatically.

### Procedure status (300–320)

**FPA-300 (R18) — Status lifecycle (backend)**: A procedure's final status is reached in two stages from two distinct features:

- **Stage 1 — Fund reconciliation** (manual or automatic): the procedure goes from `Created` to `Reconciliated` (full payment accepted) or `PartiallyReconciled` (disputed amount, see FPA-210B). In both cases, `fund_reconciliation_date` is set to the group's payment date and `actual_payment_amount` is set.
- **Stage 2 — Bank reconciliation** (`bank-statement-match` feature): when the fund's transfer is detected on the bank statement, the procedure moves to its final status:
  - `Reconciliated` → `FundPayed`
  - `PartiallyReconciled` → `PartiallyFundPayed` (the `actual_payment_amount` from the dispute is preserved)

⚠️ As soon as a procedure in the group reaches Stage 2, the group becomes locked: it can no longer be edited or deleted.

**FPA-310 (R19) — Post-persistence consistency check (backend)**: After the fund-payment group is created, the sum of the `actual_payment_amount` of all procedures in the group must be strictly equal to the group's `total_amount`. In the import flow, `total_amount` comes from the PDF and is not computed from the `procedure_amount`s. This check is non-blocking (warning logged only).

**FPA-320 (R30) — Group status during bank reconciliation (backend)**: During reconciliation at the bank level (Stage 2 of the lifecycle, see FPA-300), the group moves to `BankPayed` status. This change is performed by the `bank-statement-auto-match` or `bank-statement-manual-match` feature depending on the flow used.

### Navigation and UX (400–460)

**FPA-400 (R20) — Display order (frontend)**: Anomalies are presented in the PDF document order (by ascending `line_index`), except `TooManyMatchIssue`s which are surfaced at the top of the list (see FPA-410).

**FPA-410 (R21) — Blocking cases (frontend)**: `TooManyMatchIssue`s are blocking — they cannot be resolved in the UI and prevent validation. They must be displayed first, before the other anomalies, so the user is immediately informed of the impossibility of validating without manual database intervention.

**FPA-420 (R22) — Resolution required before validation (frontend)**: Validation is blocked as long as not all anomalies are resolved. An anomaly is resolved when a correction or dispute has been accepted. A GroupMatch issue also needs its distributed total to equal the PDF amount (FPA-141D).

**FPA-430 (R23) — Automatic advancement (frontend)**: As soon as an anomaly is resolved, the UI automatically advances to the next unresolved anomaly (after a 500 ms delay).

**FPA-440 (R24) — Enter key = primary action (frontend)**: While no field or button has the focus and no split editor is open (FPA-251), the Enter key triggers the current card's primary action.

**FPA-440A — Enter on a SingleMatch card (frontend)**: Enter stages the correction of the card's first unresolved anomaly, in the order the card shows them; for an amount, the correction, never the dispute (FPA-210A).

**FPA-440B — Enter on a not-found card (frontend)**: Enter stages the creation of a procedure from the line (FPA-250) (owner, 2026-10-25, ticket #420).

**FPA-440C — Enter on an unresolved GroupMatch card (frontend)**: Enter does nothing; the distribution is the user's (FPA-141).

**FPA-440D — Enter on a resolved or TooManyMatch card (frontend)**: Enter moves to the next card in display order (FPA-400); on the last card it does nothing.

**FPA-450 (R25) — Global auto-correction (frontend)**: A button applies all possible corrections automatically. It is hidden if any `TooManyMatchIssue` is present or any `GroupMatchIssue` is unresolved — in those cases, manual intervention is required.

Action applied per anomaly type:

| Type                                  | Auto-correction action                                                                                                          |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `NotFoundIssue`                       | Triggers a `CreateProcedure` — unless the line is already accepted or a nearby candidate has already been linked manually       |
| `SingleMatchIssue` — `AmountMismatch` | Applies `AutoCorrection::AmountMismatch` with the PDF amount — unless a dispute is staged for the procedure (FPA-210A, FPA-211) |
| `SingleMatchIssue` — `FundMismatch`   | Applies `AutoCorrection::FundMismatch` with the PDF fund label                                                                  |
| `SingleMatchIssue` — `DateMismatch`   | Applies `AutoCorrection::DateMismatch` with the PDF date                                                                        |
| `GroupMatchIssue`                     | Not handled — button hidden as long as group issues remain unresolved                                                           |
| `TooManyMatchIssue`                   | Not handled — button hidden                                                                                                     |

**FPA-460 (R26) — Staged corrections + explicit validation (frontend)**: Corrections (correct / dispute / link / create) are **staged in memory and remain fully reversible** until the user explicitly applies them — nothing is written to the database before that point. While reviewing anomalies the user may navigate back to any already-resolved anomaly and **un-handle it** (clearing its staged correction so the anomaly returns to its editable, unresolved state) or **modify it** (un-handle, then pick a different correction). Validation is **not** triggered automatically: once every anomaly is resolved, an explicit **Validate** action applies the whole correction batch in a single operation. On failure the batch is not retried automatically; the staged corrections are preserved so the user can adjust and re-validate.

> Supersedes the previous FPA-460, which auto-triggered validation the instant all anomalies were resolved. That behaviour left no window to review or undo a staged correction before the irreversible write. Changed because corrections must be reviewable and reversible until one deliberate apply step.

**FPA-470 — Last-folder memory (frontend)**: When the user successfully picks a fund-payment PDF from the OS file dialog, the parent folder of the picked file is persisted in `localStorage` under the per-feature key `import-last-folder:fund-pdf`. On the next fund-payment import, that folder is passed to the dialog as `defaultPath`. Excel and bank-statement imports use independent slots (`import-last-folder:excel` / `import-last-folder:bank-pdf`) and do not share this default. Cancelling the dialog leaves the persisted folder untouched. If the persisted folder is no longer reachable, the native dialog opens at the OS's own fallback (home or last-used location depending on platform); no explicit fallback resolution happens in the app.

### Post-validation report (500–510)

**FPA-500 (R27) — Unreconciled-procedures report (backend + frontend)**: After validation, a report of unreconciled procedures within the PDF date range is displayed, allowing the practitioner to detect forgotten or unreimbursed procedures. A written-off procedure (PRO-340) is not listed.

**FPA-510 (R31) — Report printing (frontend)** ⚠️ _Superseded by FPR spec (`docs/spec/fund-payment-print-report.md`)_: When the report is displayed (post-validation step only), a "Print" button is present in the modal's fixed header. Full print behavior (document structure, new window, correction log) is defined in the FPR spec. The button is absent during all other workflow steps.

---

## Workflow

```
[User selects a PDF file]
          │
          ▼
[Extract PDF text] (backend)
  → No text: rejected, the modal shows why (FPA-060)
          │
          ▼
[Parse PDF into structured lines] (backend)
  → Group by fund / payment date / total
  → Total validation (sum of lines = declared total)
          │
          ▼
[Reconcile PDF lines ↔ DB procedures] (backend)
  → Groups whose stated total is not positive: left out, named in the modal (FPA-070, FPA-071)
  → No PDF line: rejected, the modal shows why (FPA-065)
  → 8 sequential passes by SSN / date / amount
  → Classification: PerfectMatch / SingleIssue / GroupIssue / TooMany / NotFound
          │
          ▼
[Display anomalies to resolve] (frontend)
  → TooManyMatchIssue shown first (blocking)
  → Then anomalies in PDF document order
  → For each anomaly: correction / dispute / link buttons
  → Resolved anomalies can be un-handled / modified (corrections staged, reversible)
  → Progress bar + automatic advancement
          │
          ▼
[All anomalies resolved?]
  → No: the user continues correcting
  → Yes: explicit "Validate" action enabled (FPA-460)
  → No group left to reconcile: the notice alone, nothing to validate (FPA-072)
          │
          ▼
[User clicks Validate → apply corrections + create fund payment] (backend)
  → A group whose stated total is not positive: rejected, nothing written (FPA-075)
  → Duplicate check: reject if the same PDF has already been imported
  → Update procedures per AutoCorrections
  → Resolve fund labels (creating funds if needed)
  → Create missing procedures / missing patients
  → Create fund-payment group
  → Update procedure statuses → Reconciliated / PartiallyReconciled
  → The five writes above happen together or not at all (FPA-076)
  → Post-persistence consistency check (non-blocking)
          │
          ▼
[Unreconciled-procedures report] (backend + frontend)
  → Date range extracted from the PDF
  → List of procedures with no fund payment in this range
          │
          ▼
[End — close the modal or view the report]
```

---

## Examples

Each example is a use case: what the user does, then what the user sees.

| ID       | Use case                                                                                 | Result                       |
| -------- | ---------------------------------------------------------------------------------------- | ---------------------------- |
| FPA-500a | 1. A September procedure is written off.<br>2. The user validates September's statement. | The report does not list it. |

## Open questions

- **FPA-070** — a group left out is recorded nowhere in the application, and the positive lines it may hold stay unreconciled. How a group the fund takes back is recorded, reconciled with the bank and linked to the procedures it concerns is still to be specified (owner, 2026-10-10: a separate entry).
