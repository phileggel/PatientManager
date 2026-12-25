use super::*;

#[test]
fn todo_019_correct_ssn_overrides_the_stored_ssn() {
    let mut patient = patient_with(Some("1234567890123"), None);

    patient.correct_ssn("2234567890123".to_string());

    assert_eq!(patient.ssn.as_deref(), Some("2234567890123"));
}

fn patient_with(ssn: Option<&str>, latest: Option<(&str, i64)>) -> Patient {
    Patient::restore(
        "p".to_string(),
        false,
        Some("Marie Dupont".to_string()),
        ssn.map(str::to_string),
        latest.map(|_| "type".to_string()),
        latest.map(|_| "fund".to_string()),
        latest.and_then(|(date, _)| date.parse().ok()),
        latest.map(|(_, amount)| amount),
    )
}

#[test]
fn test_pdu_022_a_kept_patient_without_ssn_takes_the_other_one() {
    let merged = patient_with(None, None).absorb(&patient_with(Some("1234567890123"), None));
    assert_eq!(merged.ssn.as_deref(), Some("1234567890123"));
}

#[test]
fn test_pdu_022_a_kept_patient_with_an_ssn_keeps_it() {
    let merged = patient_with(Some("1111111111111"), None)
        .absorb(&patient_with(Some("2222222222222"), None));
    assert_eq!(merged.ssn.as_deref(), Some("1111111111111"));
}

#[test]
fn test_pdu_023_the_more_recent_tracking_fields_win() {
    let older = patient_with(None, Some(("2026-01-10", 100)));
    let newer = patient_with(None, Some(("2026-03-10", 300)));

    let merged = older.clone().absorb(&newer);
    assert_eq!(merged.latest_date, newer.latest_date);
    assert_eq!(merged.latest_procedure_amount, Some(300));

    let unchanged = newer.clone().absorb(&older);
    assert_eq!(unchanged.latest_procedure_amount, Some(300));
}

#[test]
fn test_pdu_023_a_kept_patient_with_no_latest_date_takes_the_other_one() {
    let merged = patient_with(None, None).absorb(&patient_with(None, Some(("2026-03-10", 300))));
    assert_eq!(merged.latest_procedure_amount, Some(300));
    assert!(merged.latest_date.is_some());
}

fn procedure_on(date: &str, amount: i64) -> LatestProcedure {
    LatestProcedure::new(
        date.parse().expect("a date"),
        format!("type-{amount}"),
        None,
        amount,
    )
}

/// (date, type, fund, amount) the patient keeps.
fn latest(patient: &Patient) -> (Option<String>, Option<&str>, Option<&str>, Option<i64>) {
    (
        patient.latest_date.map(|date| date.to_string()),
        patient.latest_procedure_type.as_deref(),
        patient.latest_fund.as_deref(),
        patient.latest_procedure_amount,
    )
}

#[test]
fn pro_260_a_first_procedure_becomes_the_latest() {
    let mut patient = patient_with(None, None);

    assert!(patient.record_procedure(procedure_on("2026-03-10", 300)));

    let expected = (
        Some("2026-03-10".to_string()),
        Some("type-300"),
        None,
        Some(300),
    );
    assert_eq!(latest(&patient), expected);
}

#[test]
fn pro_260_a_more_recent_procedure_replaces_all_four_fields() {
    let mut patient = patient_with(None, Some(("2026-01-10", 100)));

    assert!(patient.record_procedure(procedure_on("2026-03-10", 300)));

    // The fund of the one before goes too: this one has none.
    let expected = (
        Some("2026-03-10".to_string()),
        Some("type-300"),
        None,
        Some(300),
    );
    assert_eq!(latest(&patient), expected);
}

#[test]
fn pro_260_an_older_or_same_day_procedure_changes_nothing() {
    for date in ["2026-01-09", "2026-01-10"] {
        let mut patient = patient_with(None, Some(("2026-01-10", 100)));

        assert!(!patient.record_procedure(procedure_on(date, 300)), "{date}");

        let expected = (
            Some("2026-01-10".to_string()),
            Some("type"),
            Some("fund"),
            Some(100),
        );
        assert_eq!(latest(&patient), expected, "{date}");
    }
}

#[test]
fn pro_270_the_latest_is_found_again_among_those_left() {
    let mut patient = patient_with(None, Some(("2026-05-10", 500)));

    patient.recompute_latest_procedure([
        procedure_on("2026-01-10", 100),
        procedure_on("2026-03-10", 300),
        procedure_on("2026-02-10", 200),
    ]);

    let expected = (
        Some("2026-03-10".to_string()),
        Some("type-300"),
        None,
        Some(300),
    );
    assert_eq!(latest(&patient), expected);
}

#[test]
fn pro_270_of_two_left_on_one_date_the_last_given_wins() {
    let mut patient = patient_with(None, Some(("2026-05-10", 500)));

    patient.recompute_latest_procedure([
        procedure_on("2026-03-10", 100),
        procedure_on("2026-03-10", 300),
    ]);

    assert_eq!(patient.latest_procedure_amount, Some(300));
}

#[test]
fn pro_270_none_left_clears_all_four_fields() {
    let mut patient = patient_with(None, Some(("2026-05-10", 500)));

    patient.recompute_latest_procedure([]);

    assert_eq!(latest(&patient), (None, None, None, None));
}

#[test]
fn an_edit_refuses_an_ssn_that_is_not_13_digits() {
    let stored = patient_with(Some("1234567890123"), None);
    let result = stored.edit(stored.name.clone(), Some("12345".to_string()));
    assert!(matches!(result, Err(PatientError::InvalidSsn)));
}

#[test]
fn an_ssn_is_13_ascii_digits_and_nothing_else() {
    // Arabic-Indic digits are numeric but not ASCII; 13 bytes of them are fewer than 13 digits.
    for refused in ["١٢٣٤٥٦٧٨٩٠١٢٣", "123456789012²", "12345678901٣"] {
        let result = Patient::new(
            false,
            Some("Marie Dupont".to_string()),
            Some(refused.to_string()),
        );
        assert!(matches!(result, Err(PatientError::InvalidSsn)), "{refused}");
    }
    assert!(Patient::new(
        false,
        Some("Marie Dupont".to_string()),
        Some("1234567890123".to_string())
    )
    .is_ok());
}

#[test]
fn an_edit_refuses_a_blank_name() {
    let stored = patient_with(None, None);
    let result = stored.edit(Some("   ".to_string()), None);
    assert!(matches!(result, Err(PatientError::NameEmpty)));
    let result = stored.edit(None, None);
    assert!(matches!(
        result,
        Err(PatientError::NonAnonymousRequiresName)
    ));
}

#[test]
fn an_edit_validates_only_what_changed() {
    // An SSN stored before the rule existed must not block a name correction.
    let stored = patient_with(Some("legacy-ssn"), None);
    let edited = stored
        .edit(
            Some("Marie Durand".to_string()),
            Some("legacy-ssn".to_string()),
        )
        .expect("an unchanged SSN is not validated again");
    assert_eq!(edited.name.as_deref(), Some("Marie Durand"));
    assert_eq!(edited.ssn.as_deref(), Some("legacy-ssn"));
}

#[test]
fn an_edit_does_not_take_a_stray_space_in_a_stored_value_for_a_change() {
    let stored = patient_with(Some(" legacy-ssn "), None);
    let edited = stored.edit(
        Some("Marie Durand".to_string()),
        Some("legacy-ssn".to_string()),
    );
    assert!(
        edited.is_ok(),
        "the SSN is the stored one, trimmed: it is not validated again"
    );
}

#[test]
fn a_new_patient_has_its_name_trimmed_and_a_blank_ssn_read_as_none() {
    let patient = Patient::new(
        false,
        Some("  Marie Durand ".to_string()),
        Some("  ".to_string()),
    )
    .expect("a padded name and a blank SSN are valid input");
    assert_eq!(patient.name.as_deref(), Some("Marie Durand"));
    assert_eq!(patient.ssn, None);
}

#[test]
fn a_new_patient_with_a_padded_ssn_keeps_the_13_digits() {
    let patient = Patient::new(
        false,
        Some("Marie Durand".to_string()),
        Some(" 1234567890123 ".to_string()),
    )
    .expect("13 digits with spaces around are valid input");
    assert_eq!(patient.ssn.as_deref(), Some("1234567890123"));
}

#[test]
fn an_edit_trims_the_name_and_reads_a_blank_ssn_as_none() {
    let stored = patient_with(Some("1234567890123"), None);
    let edited = stored
        .edit(Some("  Marie Durand ".to_string()), Some("   ".to_string()))
        .expect("valid edit");
    assert_eq!(edited.name.as_deref(), Some("Marie Durand"));
    assert_eq!(edited.ssn, None);

    let edited = stored
        .edit(stored.name.clone(), Some(" 9876543210987 ".to_string()))
        .expect("valid edit");
    assert_eq!(edited.ssn.as_deref(), Some("9876543210987"));
}

#[test]
fn an_edit_keeps_everything_but_the_name_and_the_ssn() {
    let stored = patient_with(None, Some(("2026-03-10", 300)));
    let edited = stored
        .edit(Some("Marie Durand".to_string()), None)
        .expect("valid edit");
    assert_eq!(edited.id, stored.id);
    assert_eq!(edited.latest_date, stored.latest_date);
    assert_eq!(edited.latest_procedure_amount, Some(300));
}

#[test]
fn new_rejects_empty_name_on_non_anonymous() {
    let result = Patient::new(false, Some("   ".to_string()), None);
    assert!(matches!(result, Err(PatientError::NameEmpty)));
}

#[test]
fn new_rejects_missing_name_on_non_anonymous() {
    let result = Patient::new(false, None, None);
    assert!(matches!(
        result,
        Err(PatientError::NonAnonymousRequiresName)
    ));
}

#[test]
fn new_rejects_invalid_ssn_too_short() {
    let result = Patient::new(false, Some("Marie".to_string()), Some("123".to_string()));
    assert!(matches!(result, Err(PatientError::InvalidSsn)));
}

#[test]
fn new_rejects_invalid_ssn_non_numeric() {
    let result = Patient::new(
        false,
        Some("Marie".to_string()),
        Some("123456789012A".to_string()),
    );
    assert!(matches!(result, Err(PatientError::InvalidSsn)));
}

#[test]
fn new_accepts_anonymous_without_name_or_ssn() {
    let result = Patient::new(true, None, None);
    assert!(result.is_ok());
}

/// FPA-242 — a patient with no SSN takes the line's, a blank one counts as none.
#[test]
fn take_missing_ssn_is_taken_only_when_there_is_none() {
    for (held, taken) in [
        (None, true),
        (Some("  "), true),
        (Some("1234567890123"), false),
    ] {
        let mut patient = Patient::new(false, Some("Marie".to_string()), None).unwrap();
        patient.ssn = held.map(str::to_string);

        assert_eq!(patient.take_missing_ssn("2234567890123"), taken, "{held:?}");

        let expected = if taken { Some("2234567890123") } else { held };
        assert_eq!(patient.ssn.as_deref(), expected, "{held:?}");
    }
}
