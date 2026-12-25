//! Integration tests of a patient the user types (`docs/spec/core/patient.md`), through
//! the service to an in-memory SQLite database.

use std::sync::Arc;

use patient_manager_app::{
    context::patient::{
        Patient, PatientError, PatientRepository, PatientService, SqlitePatientRepository,
    },
    shared::event_bus::EventBus,
};
use sqlx::sqlite::SqlitePoolOptions;

const CLAIRE_SSN: &str = "2000000000001";
const JULIE_SSN: &str = "2000000000002";

struct Ctx {
    patients: PatientService,
    repository: Arc<SqlitePatientRepository>,
}

async fn build_ctx() -> anyhow::Result<Ctx> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let repository = Arc::new(SqlitePatientRepository::new(pool));
    Ok(Ctx {
        patients: PatientService::new(repository.clone(), Arc::new(EventBus::new())),
        repository,
    })
}

impl Ctx {
    async fn add(&self, name: &str, ssn: &str) -> Result<Patient, PatientError> {
        self.patients
            .create_patient(Some(name.to_string()), Some(ssn.to_string()))
            .await
    }

    /// Saves the edit form of this patient with this name and SSN.
    async fn edit(
        &self,
        patient: &Patient,
        name: &str,
        ssn: &str,
    ) -> Result<Patient, PatientError> {
        let mut form = patient.clone();
        form.name = Some(name.to_string());
        form.ssn = Some(ssn.to_string());
        self.patients.edit_patient(form).await
    }

    /// A record written before today's rules, as it stands in the database.
    async fn old_record(&self, id: &str, name: &str, ssn: &str) -> anyhow::Result<Patient> {
        let (name, ssn) = (Some(name.to_string()), Some(ssn.to_string()));
        let old = Patient::restore(id.to_string(), false, name, ssn, None, None, None, None);
        self.repository.create_patient(old).await
    }

    /// The name and the SSN of every record, by name.
    async fn records(&self) -> anyhow::Result<Vec<(String, String)>> {
        let mut records: Vec<_> = self
            .patients
            .get_all_patients()
            .await?
            .into_iter()
            .map(|p| (p.name.unwrap_or_default(), p.ssn.unwrap_or_default()))
            .collect();
        records.sort();
        Ok(records)
    }
}

fn record(name: &str, ssn: &str) -> (String, String) {
    (name.to_string(), ssn.to_string())
}

fn is_held_by(result: Result<Patient, PatientError>, holder: &Patient) -> bool {
    matches!(result, Err(PatientError::SsnAlreadyUsed { patient_id }) if patient_id == holder.id)
}

/// PAT-S2 — the refusal names Claire's record and Julie's is not added, spaces typed or not.
#[tokio::test]
async fn pat_s2_a_new_patient_with_the_ssn_of_another_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = ctx.add("Claire", CLAIRE_SSN).await?;

    for typed in [CLAIRE_SSN, "2 00 00 00 000 001"] {
        assert!(
            is_held_by(ctx.add("Julie", typed).await, &claire),
            "{typed}"
        );
    }

    assert_eq!(ctx.records().await?, [record("Claire", CLAIRE_SSN)]);
    Ok(())
}

/// PAT-015 — the same when the SSN is typed in the edit of a recorded patient.
#[tokio::test]
async fn pat_015_an_edit_to_the_ssn_of_another_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = ctx.add("Claire", CLAIRE_SSN).await?;
    let julie = ctx.add("Julie", JULIE_SSN).await?;

    assert!(is_held_by(
        ctx.edit(&julie, "Julia", CLAIRE_SSN).await,
        &claire
    ));

    let before = [record("Claire", CLAIRE_SSN), record("Julie", JULIE_SSN)];
    assert_eq!(ctx.records().await?, before);
    Ok(())
}

/// PAT-015, PAT-031 — two old records share an SSN: the name of each can be corrected.
#[tokio::test]
async fn pat_031_records_sharing_an_ssn_can_have_their_names_corrected() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let first = ctx.old_record("old-1", "Clair", CLAIRE_SSN).await?;
    let second = ctx.old_record("old-2", "Juli", CLAIRE_SSN).await?;

    ctx.edit(&first, "Claire", CLAIRE_SSN).await?;
    ctx.edit(&second, "Julie", CLAIRE_SSN).await?;

    let after = [record("Claire", CLAIRE_SSN), record("Julie", CLAIRE_SSN)];
    assert_eq!(ctx.records().await?, after);
    Ok(())
}

/// PAT-S3 — an SSN typed as on the card is stored without its spaces.
#[tokio::test]
async fn pat_s3_an_ssn_typed_with_spaces_is_stored_without_them() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;

    ctx.add("Hugo", "1 23 45 67 890 123").await?;

    assert_eq!(ctx.records().await?, [record("Hugo", "1234567890123")]);
    Ok(())
}

/// PAT-S4 — the name of an old record with an SSN of 12 digits can be corrected.
#[tokio::test]
async fn pat_s4_an_old_record_with_a_wrong_ssn_has_its_name_corrected() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let emma = ctx.old_record("old-1", "Ema", "200000000001").await?;

    ctx.edit(&emma, "Emma", "200000000001").await?;

    assert_eq!(ctx.records().await?, [record("Emma", "200000000001")]);
    Ok(())
}

/// PAT-S5, PAT-S7, PAT-015 — a missing name, then a wrong SSN, are refused first; no record.
#[tokio::test]
async fn pat_s5_pat_s7_a_missing_name_or_a_wrong_ssn_adds_no_record() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;

    let no_name = ctx.add("", "200000000001").await;
    let short = ctx.add("Nina", "200000000001").await;

    assert!(matches!(no_name, Err(PatientError::NameEmpty)));
    assert!(matches!(short, Err(PatientError::InvalidSsn)));
    assert!(ctx.records().await?.is_empty());

    ctx.add("Claire", CLAIRE_SSN).await?;
    let no_name = ctx.add("", CLAIRE_SSN).await;
    assert!(matches!(no_name, Err(PatientError::NameEmpty)));
    Ok(())
}
