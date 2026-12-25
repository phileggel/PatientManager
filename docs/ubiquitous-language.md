# Ubiquitous Language

The words of the practice: those a user of the application could say, mostly its things (a patient,
a procedure, a fund, an account). Each has a simple definition, and the names in the code follow it.
This is no source of behaviour, which is the specs': it cites none of their rules, and holds no
translation and no name that only the code has (owner, 2026-12-25, #799).

**Rules:**

- All terms MUST be agreed with the user before use in code, tests, or docs.
- The agent MUST NOT invent or assume domain terms — propose and wait for confirmation.
- Once confirmed, the term MUST be used consistently everywhere (code, comments, specs, logs).
- A screen's wording is its mock's, chosen independently of the terms; one may be the same word (owner, 2026-11-22, #753).

Every term below is confirmed (owner, 2026-12-25).

---

## Patients

- **Patient** — a person who receives procedures. Anonymous when neither a name nor an SSN is known.

## Funds

- **Fund** — a health insurance body that pays procedures for patients, e.g. the CPAM or a
  complementary insurer. It has an identifier and a name.
- **Payment** — money received for one or more procedures, from a fund or from a patient.

## Procedures

- **Procedure** — a service given to one patient on one date, with the amount billed and the amount
  paid.
- **Procedure type** — a kind of procedure, e.g. a consultation, with its usual amount.
- **Payment method** — how a procedure was paid: cash, check, bank card or bank transfer.
- **Unpaid procedure** — a procedure on which something is still awaited, from its fund or from its
  patient.
- **Overdue procedure** — a procedure still awaiting its payment while the fund payments have
  already reached later ones.
- **Written off** — said of a procedure whose awaited amount the user accepts to lose.
- **Overpayment** — a procedure for which more was paid than was due.
- **Refund** — the money given back for an overpayment. A **linked refund** is one the fund takes
  back itself, on a later statement: the user pays nothing.

## Bank

- **Bank account** — an account of the practice, with a name and, when known, an IBAN.
- **Bank entry** — a payment received on an account, a fund's wire or a patient's direct payment, or
  a refund paid out.
- **Bank statement label** — the words by which a bank statement names who paid, remembered with the
  fund they stand for.

## What is done to them

- **Reconcile** a procedure — attach it to the fund payment that pays it.
- **Dispute** a procedure — record that the fund paid less than billed.
- **Correct** a procedure or a patient — replace what is recorded with what a fund statement says.
- **Write off** a procedure — accept to lose what it still awaits.
- **Edit** — change something from its form.
