# Contract — Patient

> Domain: patient
> Backend module: context/patient; `delete_patient` in use_cases/procedure_orchestration
> Last updated by: `patient` spec (#367), 2026-12-25

## Commands

### `add_patient` — PAT-010 to PAT-015, PAT-020

Creates a new patient. Used from the add-patient panel and from the inline-creation form inside the procedure form; the Excel import creates its patients in a batch, not through this command. SSN is optional (PAT-012); if provided it must be valid, 13 ASCII digits (PAT-013), and no other patient's (PAT-015). A patient created here is never anonymous (PAT-020), so a name is required (PAT-010). The name is trimmed (PAT-011), every whitespace of the SSN removed (PAT-013A) and a blank SSN read as none, as for `update_patient`: the screen sends what was typed.

- **Args:** `name: Option<String>, ssn: Option<String>`
- **Returns:** `Patient`
- **Errors:** `NameEmpty`, `NonAnonymousRequiresName` (PAT-010), `InvalidSsn` (PAT-013), `SsnAlreadyUsed { patient_id }` (PAT-015), `DatabaseError`; a refused name is judged before the SSN (PAT-014)

---

### `read_all_patients`

Returns all patients. Used to populate the patient ComboboxField in the procedure form.

- **Args:** —
- **Returns:** `Vec<Patient>`
- **Errors:** `DatabaseError`

---

### `update_patient` — PAT-010 to PAT-015, PAT-030 to PAT-033

Saves a user's edit of a patient's name and SSN onto the stored patient. Both are read as for `add_patient`, and compared with the stored values read the same way (PAT-032). Only a value the edit changes is validated (PAT-031): a name that became blank (for a patient who is not anonymous), an SSN that is not 13 ASCII digits or one another patient holds is refused, while a value stored before these rules existed does not block the correction of the other. One exception (PAT-031): a patient who is not anonymous and was stored without a name needs one, even when the edit changes the SSN alone. Nothing else of the `Patient` sent is written — the tracking fields stay as stored (PAT-030).

- **Args:** `patient: Patient`
- **Returns:** `Patient`
- **Errors:** `NameEmpty`, `NonAnonymousRequiresName` (PAT-010), `InvalidSsn` (PAT-013), `SsnAlreadyUsed { patient_id }` (PAT-015), `PatientNotFound` (PAT-033), `DatabaseError`; a refused name is judged before the SSN (PAT-014)

---

### `delete_patient` — PRO-296 to PRO-298

Deletes a patient with its duplicate dismissals; its name and SSN leave the database. Refuses a patient procedures name, with their count. An unknown id is not an error: the command succeeds and changes nothing. Handled by the `procedure_orchestration` use case.

- **Args:** `id: String`
- **Returns:** `()`
- **Errors:** `PatientInUse { procedure_count }` (PRO-296), `DatabaseError`

---

## Errors

`SsnAlreadyUsed { patient_id }` names the patient who holds the SSN by its id alone; the screen finds the name among the patients it holds. No refusal carries an SSN (PAT-013B).

## Shared Types

```rust
struct Patient {
    id: String,
    name: Option<String>,
    ssn: Option<String>,         // 13 ASCII digits when present
    is_anonymous: bool,
    temp_id: Option<String>,                // batch import only; absent on the wire otherwise
    // tracking fields, written by the procedure flows, never by `update_patient`:
    latest_procedure_type: Option<String>,  // procedure type id
    latest_fund: Option<String>,            // fund id
    latest_date: Option<NaiveDate>,
    latest_procedure_amount: Option<i64>,   // thousandths of a euro
}
```

## Events

`PatientUpdated` — published after `add_patient`, `update_patient` and `delete_patient` succeed, an update that changes no value included (PAT-051), never after a refusal (PAT-050); the frontend reloads its patients on it.

## Changelog

- 2026-12-25 — #367: `add_patient` and `update_patient` refuse an SSN another patient holds, with the new `SsnAlreadyUsed { patient_id }` (PAT-015); every whitespace of a typed SSN is removed, not only around it (PAT-013A).
- 2026-11-14 — #646: the pointers to the removed screen rules PRO-080 and PRO-150 are gone. No signature, type or error change.
- 2026-11-08 — `delete_patient` (#591, PRO-296 to PRO-298): a patient is really deleted with its dismissals; a patient with procedures is refused with `PatientInUse`; the command moves to the `procedure_orchestration` use case.
