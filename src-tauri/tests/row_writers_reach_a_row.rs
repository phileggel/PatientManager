//! #378 — a row writer a unit of work calls fails when its row is gone: the
//! transaction is then rolled back, never committed without one of its writes.

use chrono::NaiveDate;
use patient_manager_app::context::{
    bank::{BankAccount, BankAccountType, BankEntry, BankEntryType, SqliteBankEntryRepository},
    fund::{FundPaymentGroupStatus, SqliteFundPaymentRepository},
    patient::{Patient, SqlitePatientRepository},
    procedure::{PaymentMethod, Procedure, ProcedureStatus, SqliteProcedureRepository},
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

async fn empty_database() -> anyhow::Result<SqlitePool> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 15).expect("a real date")
}

/// The write failed, and says which row it did not find.
fn assert_names_the_row(written: anyhow::Result<()>, row: &str) {
    let refusal = written.expect_err("no row was written").to_string();
    assert!(refusal.contains(row), "{refusal}");
}

#[tokio::test]
async fn updating_a_patient_that_is_gone_fails() -> anyhow::Result<()> {
    let mut conn = empty_database().await?.acquire().await?;
    let patient = Patient::new(false, Some("Marie".to_string()), None)?;

    let written = SqlitePatientRepository::update_in(&mut conn, &patient).await;

    assert_names_the_row(written, &patient.id);
    Ok(())
}

#[tokio::test]
async fn updating_a_procedure_that_is_gone_fails() -> anyhow::Result<()> {
    let mut conn = empty_database().await?.acquire().await?;
    let procedure = Procedure::new(
        "patient-1".to_string(),
        None,
        "type-1".to_string(),
        day(),
        10_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )?;

    let written = SqliteProcedureRepository::update_in(&mut conn, &procedure).await;

    assert_names_the_row(written, &procedure.id);
    Ok(())
}

#[tokio::test]
async fn updating_a_bank_entry_that_is_gone_fails() -> anyhow::Result<()> {
    let mut conn = empty_database().await?.acquire().await?;
    let entry = BankEntry {
        id: "entry-1".to_string(),
        transfer_date: day(),
        amount: 10_000,
        transfer_type: BankEntryType::FundWire,
        bank_account: BankAccount {
            name: "Current".to_string(),
            iban: None,
            id: "account-1".to_string(),
            account_type: BankAccountType::Bank,
        },
    };

    let written = SqliteBankEntryRepository::update_in(&mut conn, &entry).await;

    assert_names_the_row(written, "entry-1");
    Ok(())
}

#[tokio::test]
async fn setting_the_status_of_a_group_that_is_gone_fails() -> anyhow::Result<()> {
    let mut conn = empty_database().await?.acquire().await?;

    let written = SqliteFundPaymentRepository::update_group_status_in(
        &mut conn,
        "group-1",
        FundPaymentGroupStatus::BankPaid,
    )
    .await;

    assert_names_the_row(written, "group-1");
    Ok(())
}
