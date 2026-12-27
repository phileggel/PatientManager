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
fn pro_270_of_two_left_on_one_date_the_first_recorded_wins() {
    let mut patient = patient_with(None, Some(("2026-05-10", 500)));

    patient.recompute_latest_procedure([
        procedure_on("2026-03-10", 100),
        procedure_on("2026-03-10", 300),
    ]);

    assert_eq!(patient.latest_procedure_amount, Some(100));
}

#[test]
fn pro_270_none_left_clears_all_four_fields() {
    let mut patient = patient_with(None, Some(("2026-05-10", 500)));

    patient.recompute_latest_procedure([]);

    assert_eq!(latest(&patient), (None, None, None, None));
}

#[test]
fn pat_013_an_edit_refuses_an_ssn_that_is_not_13_digits() {
    let stored = patient_with(Some("1234567890123"), None);
    let result = stored.edit(stored.name.clone(), Some("12345".to_string()));
    assert!(matches!(result, Err(PatientError::InvalidSsn)));
}

#[test]
fn pat_013_an_ssn_is_13_ascii_digits_and_nothing_else() {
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
fn pat_010_an_edit_refuses_a_blank_name() {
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
fn pat_031_an_edit_validates_only_what_changed() {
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
fn pat_032_a_stray_space_in_a_stored_value_is_no_change() {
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
fn pat_011_pat_012_a_new_patient_has_its_name_trimmed_and_a_blank_ssn_read_as_none() {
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
fn pat_013a_a_new_patient_with_a_padded_ssn_keeps_the_13_digits() {
    let patient = Patient::new(
        false,
        Some("Marie Durand".to_string()),
        Some(" 1234567890123 ".to_string()),
    )
    .expect("13 digits with spaces around are valid input");
    assert_eq!(patient.ssn.as_deref(), Some("1234567890123"));
}

#[test]
fn pat_013a_every_whitespace_of_a_typed_ssn_is_removed() {
    for typed in [
        "1 23 45 67 890 123",
        "1\u{a0}234\u{202f}567890123",
        "\t1234567 890123\n",
    ] {
        let stored = patient_with(None, None);
        let edited = stored.edit(stored.name.clone(), Some(typed.to_string()));
        assert!(
            matches!(&edited, Ok(p) if p.ssn.as_deref() == Some("1234567890123")),
            "{typed:?}"
        );
    }
}

#[test]
fn pat_014_a_missing_name_and_a_wrong_ssn_are_refused_for_the_name() {
    let result = Patient::new(false, Some(" ".to_string()), Some("123".to_string()));
    assert!(matches!(result, Err(PatientError::NameEmpty)));
    let stored = patient_with(None, None);
    let result = stored.edit(Some(" ".to_string()), Some("123".to_string()));
    assert!(matches!(result, Err(PatientError::NameEmpty)));
}

#[test]
fn pat_032_a_space_inside_a_stored_ssn_is_no_change() {
    let stored = patient_with(Some("1 234567890123"), None);
    let edited = stored
        .edit(stored.name.clone(), Some("1234567890123".to_string()))
        .expect("the SSN is the stored one");
    assert_eq!(edited.changed_ssn_from(&stored), None);
}

#[test]
fn pat_031_a_patient_stored_without_a_name_needs_one_at_the_first_edit() {
    let mut stored = patient_with(None, None);
    stored.name = None;
    let ssn = Some("1234567890123".to_string());
    let result = stored.edit(None, ssn.clone());
    assert!(matches!(
        result,
        Err(PatientError::NonAnonymousRequiresName)
    ));
    // What the edit form sends for a field left empty.
    let result = stored.edit(Some(String::new()), ssn);
    assert!(matches!(result, Err(PatientError::NameEmpty)));
}

#[test]
fn pat_011_pat_012_an_edit_trims_the_name_and_reads_a_blank_ssn_as_none() {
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
fn pat_030_an_edit_keeps_everything_but_the_name_and_the_ssn() {
    let stored = patient_with(None, Some(("2026-03-10", 300)));
    let edited = stored
        .edit(Some("Marie Durand".to_string()), None)
        .expect("valid edit");
    assert_eq!(edited.id, stored.id);
    assert_eq!(latest(&edited), latest(&stored));
    assert!(!edited.is_anonymous);
}

#[test]
fn pat_010_new_rejects_empty_name_on_non_anonymous() {
    let result = Patient::new(false, Some("   ".to_string()), None);
    assert!(matches!(result, Err(PatientError::NameEmpty)));
}

#[test]
fn pat_010_new_rejects_missing_name_on_non_anonymous() {
    let result = Patient::new(false, None, None);
    assert!(matches!(
        result,
        Err(PatientError::NonAnonymousRequiresName)
    ));
}

#[test]
fn pat_s7_new_rejects_invalid_ssn_too_short() {
    let result = Patient::new(false, Some("Marie".to_string()), Some("123".to_string()));
    assert!(matches!(result, Err(PatientError::InvalidSsn)));
}

#[test]
fn pat_013_new_rejects_invalid_ssn_non_numeric() {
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

/// PAT-015, FPA-245 — the SSN is another patient's as soon as one of its holders is not
/// this one, whatever the order of the holders.
#[test]
fn pat_015_an_ssn_is_anothers_when_one_of_its_holders_is_not_this_patient() {
    let [claire, julie] = ["claire", "julie"].map(str::to_string);

    assert_eq!(other_ssn_holder([], "claire"), None);
    assert_eq!(other_ssn_holder([&claire], "claire"), None);
    assert_eq!(other_ssn_holder([&julie], "claire"), Some(&julie));
    assert_eq!(other_ssn_holder([&claire, &julie], "claire"), Some(&julie));
}

fn of_reserved_type(date: &str, amount: i64) -> LatestProcedure {
    LatestProcedure::new(
        date.parse().unwrap(),
        RESERVED_PROCEDURE_TYPE_ID.to_string(),
        None,
        amount,
    )
}

#[test]
fn pro_261_a_negative_procedure_is_never_the_latest() {
    let mut patient = patient_with(None, Some(("2026-01-10", 100)));

    assert!(!patient.record_procedure(procedure_on("2026-03-10", -300)));
    assert_eq!(patient.latest_procedure_amount, Some(100));

    patient.recompute_latest_procedure([
        procedure_on("2026-02-10", 200),
        procedure_on("2026-03-10", -300),
    ]);
    assert_eq!(patient.latest_procedure_amount, Some(200));
}

#[test]
fn pro_261_a_procedure_billed_at_zero_can_be_the_latest() {
    let mut patient = patient_with(None, Some(("2026-01-10", 100)));

    assert!(patient.record_procedure(procedure_on("2026-03-10", 0)));
}

#[test]
fn pro_263_a_creation_of_the_reserved_type_keeps_the_type_known() {
    for (known, expected) in [(Some(("2026-01-10", 100)), Some("type")), (None, None)] {
        let mut patient = patient_with(None, known);

        assert!(patient.record_procedure(of_reserved_type("2026-03-10", 300)));

        assert_eq!(patient.latest_procedure_type.as_deref(), expected);
        assert_eq!(patient.latest_procedure_amount, Some(300));
    }
}

#[test]
fn pro_263_a_recompute_takes_the_type_of_the_most_recent_other_type() {
    let mut patient = patient_with(None, Some(("2026-05-10", 500)));

    patient.recompute_latest_procedure([
        procedure_on("2026-01-10", 100),
        procedure_on("2026-02-10", 200),
        procedure_on("2026-02-20", -50),
        of_reserved_type("2026-03-10", 300),
    ]);
    assert_eq!(patient.latest_procedure_type.as_deref(), Some("type-200"));
    assert_eq!(patient.latest_procedure_amount, Some(300));

    patient.recompute_latest_procedure([of_reserved_type("2026-03-10", 300)]);
    assert_eq!(patient.latest_procedure_type, None);
}

#[test]
fn pro_263_a_stored_reserved_type_counts_as_none() {
    let stored = Patient::restore(
        "p".to_string(),
        false,
        Some("Marie Dupont".to_string()),
        None,
        Some(RESERVED_PROCEDURE_TYPE_ID.to_string()),
        None,
        "2026-01-10".parse().ok(),
        Some(100),
    );

    assert_eq!(stored.latest_procedure_type, None);
}

#[test]
fn pdu_023_the_type_is_the_other_s_when_one_of_the_two_has_none() {
    let mut untyped = patient_with(None, Some(("2026-03-10", 300)));
    untyped.latest_procedure_type = None;
    let typed = patient_with(None, Some(("2026-01-10", 100)));

    for merged in [
        typed.clone().absorb(&untyped),
        untyped.clone().absorb(&typed),
    ] {
        assert_eq!(merged.latest_procedure_type.as_deref(), Some("type"));
        assert_eq!(merged.latest_procedure_amount, Some(300));
    }
}

#[test]
fn exi_190_a_recompute_tells_whether_a_field_changed() {
    let mut patient = patient_with(None, None);

    assert!(patient.recompute_latest_procedure([procedure_on("2026-01-10", 100)]));
    assert!(!patient.recompute_latest_procedure([procedure_on("2026-01-10", 100)]));
}
