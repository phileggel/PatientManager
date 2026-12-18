use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::context::patient::test_helpers::{make_patient, make_patient_with_id};

async fn setup_test_repo() -> SqlitePatientRepository {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("Failed to connect to in-memory database");

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");

    SqlitePatientRepository { pool }
}

async fn two_patients(db: &SqlitePatientRepository) -> anyhow::Result<()> {
    db.create_patient(make_patient_with_id("a")).await?;
    db.create_patient(make_patient_with_id("b")).await?;
    Ok(())
}

#[tokio::test]
async fn test_pdu_030_a_dismissal_is_stored_once_whatever_the_direction() -> anyhow::Result<()> {
    let db = setup_test_repo().await;
    two_patients(&db).await?;

    db.save_duplicate_dismissal("b", "a").await?;
    // PDU-031 — a second dismissal, in the other direction, changes nothing.
    db.save_duplicate_dismissal("a", "b").await?;

    assert_eq!(
        db.read_duplicate_dismissals().await?,
        vec![("a".to_string(), "b".to_string())]
    );
    Ok(())
}

#[tokio::test]
async fn read_patients_by_ids_gives_the_known_ones_and_none_for_no_id() -> anyhow::Result<()> {
    let db = setup_test_repo().await;
    two_patients(&db).await?;
    db.create_patient(make_patient_with_id("c")).await?;

    let ids = ["a", "c", "gone"].map(str::to_string);
    let mut found: Vec<String> = (db.read_patients_by_ids(&ids).await?)
        .into_iter()
        .map(|patient| patient.id)
        .collect();
    found.sort();
    let none = db.read_patients_by_ids(&[]).await?;

    assert_eq!(found, ["a", "c"]);
    assert!(none.is_empty());
    Ok(())
}

#[tokio::test]
async fn test_pdu_026_the_dismissals_of_a_patient_are_removed() -> anyhow::Result<()> {
    let db = setup_test_repo().await;
    two_patients(&db).await?;
    db.create_patient(make_patient_with_id("c")).await?;
    db.save_duplicate_dismissal("a", "b").await?;
    db.save_duplicate_dismissal("a", "c").await?;

    let mut conn = db.pool.acquire().await?;
    SqlitePatientRepository::delete_duplicate_dismissals_of_in(&mut conn, "b").await?;
    drop(conn);

    assert_eq!(
        db.read_duplicate_dismissals().await?,
        vec![("a".to_string(), "c".to_string())]
    );
    Ok(())
}

#[tokio::test]
async fn test_add_patient() -> anyhow::Result<()> {
    let db = setup_test_repo().await;
    let new_patient = Patient::new(false, Some("Marie Dupont".to_string()), None)?;

    let saved_patient = db.create_patient(new_patient.clone()).await?;

    assert_eq!(saved_patient.id, new_patient.id);
    assert!(!saved_patient.is_anonymous);
    assert_eq!(saved_patient.name, Some("Marie Dupont".to_string()));
    assert!(saved_patient.ssn.is_none());
    assert!(saved_patient.latest_procedure_type.is_none());
    assert!(saved_patient.latest_fund.is_none());
    assert!(saved_patient.latest_date.is_none());
    assert!(saved_patient.latest_procedure_amount.is_none());

    Ok(())
}

#[tokio::test]
async fn test_read_all_patients() {
    let db = setup_test_repo().await;
    let new_patient1 = make_patient_with_id("patient-1");
    let new_patient2 = make_patient_with_id("patient-2");

    let patient1 = db.create_patient(new_patient1.clone()).await.unwrap();
    let patient2 = db.create_patient(new_patient2.clone()).await.unwrap();

    let patients = db.read_all_patients().await.unwrap();
    assert_eq!(patients.len(), 2);

    let ids: Vec<String> = patients.iter().map(|p| p.id.clone()).collect();
    assert!(ids.contains(&patient1.id));
    assert!(ids.contains(&patient2.id));
}

#[tokio::test]
async fn test_update_patient() {
    let db = setup_test_repo().await;
    let new_patient = Patient::new(false, Some("Initial".to_string()), None).unwrap();

    let saved_patient = db.create_patient(new_patient).await.unwrap();

    let test_date = NaiveDate::from_ymd_opt(2024, 1, 15).unwrap();

    let updated_patient = Patient::restore(
        saved_patient.id.clone(),
        true,
        Some("Marie Dupont".to_string()),
        Some("1234567890123".to_string()),
        Some("type-123".to_string()),
        Some("fund-456".to_string()),
        Some(test_date),
        Some(150000),
    );

    db.update_patient(updated_patient).await.unwrap();

    let patients = db.read_all_patients().await.unwrap();
    assert_eq!(patients.len(), 1);
    assert!(patients[0].is_anonymous);
    assert_eq!(patients[0].name, Some("Marie Dupont".to_string()));
    assert_eq!(patients[0].ssn, Some("1234567890123".to_string()));
    assert_eq!(
        patients[0].latest_procedure_type,
        Some("type-123".to_string())
    );
    assert_eq!(patients[0].latest_fund, Some("fund-456".to_string()));
    assert_eq!(patients[0].latest_date, Some(test_date));
    assert_eq!(patients[0].latest_procedure_amount, Some(150000));
}

#[tokio::test]
async fn test_find_patient_by_ssn_exists() {
    let db = setup_test_repo().await;
    let new_patient = make_patient();

    let created = db.create_patient(new_patient).await.unwrap();
    let found = db.find_patient_by_ssn("1234567890123").await.unwrap();

    assert!(found.is_some());
    let found_patient = found.unwrap();
    assert_eq!(found_patient.id, created.id);
    assert_eq!(found_patient.ssn, Some("1234567890123".to_string()));
}

#[tokio::test]
async fn find_patients_by_ssns_gives_the_holders_in_one_read() -> anyhow::Result<()> {
    let db = setup_test_repo().await;
    let mut other = make_patient_with_id("b");
    other.ssn = Some("2222222222222".to_string());
    let mut no_ssn = make_patient_with_id("c");
    no_ssn.ssn = None;
    db.create_patient(make_patient_with_id("a")).await?;
    db.create_patient(other).await?;
    db.create_patient(no_ssn).await?;

    let ssns = ["1234567890123", "2222222222222", "9999999999999"].map(str::to_string);
    let mut found: Vec<String> = (db.find_patients_by_ssns(&ssns).await?)
        .into_iter()
        .map(|patient| patient.id)
        .collect();
    found.sort();

    assert_eq!(found, ["a", "b"]);
    assert!(db.find_patients_by_ssns(&[]).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn test_find_patient_by_ssn_not_found() {
    let db = setup_test_repo().await;
    let found = db.find_patient_by_ssn("9876543210987").await.unwrap();
    assert!(found.is_none());
}

/// EXI-080 — name lookup returns the SSN-bearing row when both an
/// SSN-bearing and a blank-SSN row match the name (case-insensitive).
#[tokio::test]
async fn test_find_patient_by_name_prefers_ssn_bearing() {
    let db = setup_test_repo().await;

    let blank = Patient::new(false, Some("Alice Dupont".to_string()), None).unwrap();
    let blank_id = blank.id.clone();
    db.create_patient(blank).await.unwrap();

    let with_ssn = Patient::new(
        false,
        Some("Alice Dupont".to_string()),
        Some("1234567890123".to_string()),
    )
    .unwrap();
    let with_ssn_id = with_ssn.id.clone();
    db.create_patient(with_ssn).await.unwrap();

    let found = db
        .find_patient_by_name("alice dupont")
        .await
        .unwrap()
        .expect("a patient should match");
    assert_eq!(found.id, with_ssn_id, "SSN-bearing row should win");
    assert_ne!(found.id, blank_id);
}

/// EXI-080 — when only blank-SSN rows match, one of them is returned.
#[tokio::test]
async fn test_find_patient_by_name_returns_blank_when_no_ssn_match() {
    let db = setup_test_repo().await;
    let blank = Patient::new(false, Some("Alice Dupont".to_string()), None).unwrap();
    let blank_id = blank.id.clone();
    db.create_patient(blank).await.unwrap();

    let found = db.find_patient_by_name("Alice Dupont").await.unwrap();
    assert_eq!(found.map(|p| p.id), Some(blank_id));
}

/// EXI-080 — no match returns None.
#[tokio::test]
async fn test_find_patient_by_name_no_match() {
    let db = setup_test_repo().await;
    let found = db.find_patient_by_name("Nobody Here").await.unwrap();
    assert!(found.is_none());
}

/// EXI-080 — accented-character case folding must match symmetrically.
/// SQLite's `LOWER()` folds only ASCII, so a DB row `"élodie dupont"`
/// looked up by an Excel row `"Élodie Dupont"` must still resolve as
/// a match (otherwise dedup creates a fresh row on every re-import).
#[tokio::test]
async fn test_find_patient_by_name_matches_unicode_case_folding() {
    let db = setup_test_repo().await;

    let patient = Patient::new(false, Some("élodie dupont".to_string()), None).unwrap();
    let patient_id = patient.id.clone();
    db.create_patient(patient).await.unwrap();

    let found = db.find_patient_by_name("Élodie Dupont").await.unwrap();
    assert_eq!(
        found.map(|p| p.id),
        Some(patient_id),
        "Unicode case folding must match accented characters symmetrically"
    );
}

/// EXI-080 — empty-string SSN is treated as "no SSN" by the priority
/// clause, not as a distinct SSN value (covers DB rows persisted with
/// `""` instead of `NULL`).
#[tokio::test]
async fn test_find_patient_by_name_empty_ssn_string_treated_as_missing() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("Failed to connect to in-memory database");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");
    let db = SqlitePatientRepository { pool: pool.clone() };

    // Two rows: one with empty-string SSN, one with a real SSN.
    let empty_id = uuid::Uuid::new_v4().to_string();
    sqlx::query!(
        "INSERT INTO patient (id, is_anonymous, name, ssn) VALUES (?, 0, 'Alice Dupont', '')",
        empty_id,
    )
    .execute(&pool)
    .await
    .unwrap();

    let with_ssn = Patient::new(
        false,
        Some("Alice Dupont".to_string()),
        Some("1234567890123".to_string()),
    )
    .unwrap();
    let with_ssn_id = with_ssn.id.clone();
    db.create_patient(with_ssn).await.unwrap();

    let found = db
        .find_patient_by_name("Alice Dupont")
        .await
        .unwrap()
        .expect("a patient should match");
    assert_eq!(
        found.id, with_ssn_id,
        "row with real SSN should win over row with empty-string SSN"
    );
}

/// PRO-297 — a patient nothing names is really deleted: name and SSN leave the
/// table; a procedure naming it makes the foreign key refuse (PRO-296).
#[tokio::test]
async fn test_591_delete_in_removes_the_row_unless_a_procedure_names_it() {
    let db = setup_test_repo().await;
    let alone = db.create_patient(make_patient()).await.unwrap();
    let named = db
        .create_patient(Patient::new(false, Some("Marie Dupont".to_string()), None).unwrap())
        .await
        .unwrap();
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO procedure (id, patient_id, procedure_type_id, procedure_date, billed_amount, payment_status) VALUES ('p', ?, 'import-pdf', '2026-01-20', 100, 'CREATED')")
        .bind(&named.id)
        .execute(&db.pool)
        .await
        .unwrap();
    let mut conn = db.pool.acquire().await.unwrap();

    let removed = SqlitePatientRepository::delete_in(&mut conn, &alone.id)
        .await
        .unwrap();
    let refused = SqlitePatientRepository::delete_in(&mut conn, &named.id)
        .await
        .unwrap();
    let unknown = SqlitePatientRepository::delete_in(&mut conn, "unknown")
        .await
        .unwrap();

    assert_eq!((removed, refused, unknown), (true, false, false));
    let ssn_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM patient WHERE ssn = '1234567890123'")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(ssn_rows, 0);
    assert!(SqlitePatientRepository::exists_in(&mut conn, &named.id)
        .await
        .unwrap());
}
