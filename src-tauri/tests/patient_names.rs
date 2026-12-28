//! A patient typed with a name already recorded, or a close one: asked about before a second
//! record (`docs/spec/core/patient.md`), proposed and merged after
//! (`docs/spec/core/patient-duplicates.md`). On an in-memory SQLite database.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        patient::{Patient, PatientError, PatientService, SqlitePatientRepository},
        procedure::{
            PaymentMethod, ProcedureService, ProcedureStatus, ProcedureTypeService,
            SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::patient_duplicates::{
        PairReason, PatientDuplicatesError, PatientDuplicatesOrchestrator, PatientDuplicatesTask,
        PatientSummary,
    },
};
use sqlx::sqlite::SqlitePoolOptions;

const CLAIRE: &str = "2000000000001";
const OTHER: &str = "2000000000002";

struct Ctx {
    patients: Arc<PatientService>,
    procedures: Arc<ProcedureService>,
    names: PatientDuplicatesOrchestrator,
    type_id: String,
}

async fn build_ctx() -> anyhow::Result<Ctx> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let bus = Arc::new(EventBus::new());
    let patients = Arc::new(PatientService::new(
        Arc::new(SqlitePatientRepository::new(pool.clone())),
        bus.clone(),
    ));
    let procedures = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(pool.clone())),
        bus.clone(),
    ));
    let types = Arc::new(SqliteProcedureTypeRepository::new(pool.clone()));
    let procedure_type = ProcedureTypeService::new(types, bus)
        .add_procedure_type("Consultation".to_string(), 0, None)
        .await?;
    Ok(Ctx {
        names: PatientDuplicatesOrchestrator::new(
            patients.clone(),
            procedures.clone(),
            Arc::new(SqlxTransactionManager::new(pool)),
        ),
        patients,
        procedures,
        type_id: procedure_type.id,
    })
}

impl Ctx {
    /// Recorded with no question: the user confirmed.
    async fn recorded(&self, name: &str, ssn: Option<&str>) -> anyhow::Result<Patient> {
        Ok(self.type_in(name, ssn, true).await?)
    }

    async fn type_in(
        &self,
        name: &str,
        ssn: Option<&str>,
        is_confirmed: bool,
    ) -> Result<Patient, PatientDuplicatesError> {
        self.names
            .record_patient(
                Some(name.to_string()),
                ssn.map(str::to_string),
                is_confirmed,
            )
            .await
    }

    async fn procedures_of(&self, patient: &Patient) -> anyhow::Result<usize> {
        let of_patient = self
            .procedures
            .read_procedures_by_patient_id(&patient.id)
            .await?;
        Ok(of_patient.len())
    }

    async fn add_procedure(&self, patient: &Patient, day: u32) -> anyhow::Result<()> {
        self.procedures
            .create_procedure(
                patient.id.clone(),
                None,
                self.type_id.clone(),
                NaiveDate::from_ymd_opt(2026, 12, day).expect("a valid date"),
                38_000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await?;
        Ok(())
    }

    async fn names_recorded(&self) -> anyhow::Result<Vec<String>> {
        let patients = self.patients.get_all_patients().await?;
        let mut names: Vec<String> = patients.into_iter().filter_map(|p| p.name).collect();
        names.sort();
        Ok(names)
    }

    async fn pairs(&self) -> anyhow::Result<Vec<(String, String, PairReason)>> {
        let pairs = self.names.list_pairs().await?;
        Ok(pairs
            .into_iter()
            .map(|pair| (pair.first.name, pair.second.name, pair.reason))
            .collect())
    }
}

/// Those the question shows, or a failure of the test.
fn asked(result: Result<Patient, PatientDuplicatesError>) -> Vec<PatientSummary> {
    match result {
        Err(PatientDuplicatesError::Task(PatientDuplicatesTask::PatientMaybeRecorded {
            patients,
        })) => patients,
        other => panic!("expected PatientMaybeRecorded, got {other:?}"),
    }
}

#[tokio::test]
async fn pat_s8_a_mistyped_name_from_the_procedure_window() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = ctx.recorded("Claire Martin", None).await?;
    ctx.add_procedure(&claire, 3).await?;
    ctx.add_procedure(&claire, 14).await?;

    let shown = asked(ctx.type_in("Clare Martin", Some(CLAIRE), false).await);

    assert_eq!(
        shown,
        [PatientSummary {
            id: claire.id.clone(),
            name: "Claire Martin".to_string(),
            ssn: None,
            procedure_count: 2,
            latest_procedure_date: NaiveDate::from_ymd_opt(2026, 12, 14),
        }]
    );

    let typed = Some(CLAIRE.to_string());
    let chosen = ctx.names.choose_recorded(&claire.id, typed).await?;

    assert_eq!(chosen.id, claire.id);
    assert_eq!(chosen.ssn.as_deref(), Some(CLAIRE));
    assert_eq!(ctx.names_recorded().await?, ["Claire Martin"]);
    let stored = ctx.patients.read_patient(&claire.id).await?;
    assert_eq!(stored.and_then(|p| p.ssn).as_deref(), Some(CLAIRE));
    Ok(())
}

#[tokio::test]
async fn pat_026_the_ssn_recorded_already_stays() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = ctx.recorded("Claire Martin", Some(CLAIRE)).await?;

    for typed in [Some(OTHER.to_string()), Some(" ".to_string()), None] {
        let chosen = ctx.names.choose_recorded(&claire.id, typed).await?;
        assert_eq!(chosen.ssn.as_deref(), Some(CLAIRE));
    }

    let gone = ctx.names.choose_recorded("gone", None).await;
    assert!(matches!(
        gone,
        Err(PatientDuplicatesError::Patient(
            PatientError::PatientNotFound
        ))
    ));
    Ok(())
}

#[tokio::test]
async fn pat_s9_first_and_last_names_swapped() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let hugo = ctx.recorded("Hugo Petit", None).await?;

    let shown = asked(ctx.type_in("Petit Hugo", None, false).await);

    assert_eq!(shown.first().map(|p| &p.id), Some(&hugo.id));
    assert_eq!(ctx.names_recorded().await?, ["Hugo Petit"]);
    Ok(())
}

#[tokio::test]
async fn pat_s10_a_real_namesake() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    ctx.type_in("Julie Durand", None, false).await?;
    asked(ctx.type_in("Julie Durand", None, false).await);

    ctx.type_in("Julie Durand", None, true).await?;

    let julie = "Julie Durand".to_string();
    assert_eq!(
        ctx.pairs().await?,
        [(julie.clone(), julie, PairReason::SameName)]
    );
    Ok(())
}

#[tokio::test]
async fn pat_s11_a_corrected_name_becomes_close_to_another() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    ctx.recorded("Nina Blanc", None).await?;
    let mut lina = ctx.recorded("Lina Noir", None).await?;

    lina.name = Some("Lina Blanc".to_string());
    ctx.patients.edit_patient(lina).await?;

    assert_eq!(ctx.names_recorded().await?, ["Lina Blanc", "Nina Blanc"]);
    assert_eq!(ctx.pairs().await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn pat_023_what_the_patients_own_rules_refuse_is_told_first() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = ctx.recorded("Claire Martin", Some(CLAIRE)).await?;

    let held = ctx.type_in("Clare Martin", Some(CLAIRE), false).await;
    let malformed = ctx.type_in("Clare Martin", Some("12"), false).await;

    assert!(matches!(
        held,
        Err(PatientDuplicatesError::Patient(PatientError::SsnAlreadyUsed { patient_id }))
            if patient_id == claire.id
    ));
    assert!(matches!(
        malformed,
        Err(PatientDuplicatesError::Patient(PatientError::InvalidSsn))
    ));
    Ok(())
}

#[tokio::test]
async fn pdu_s1_a_mistyped_patient_is_merged() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = ctx.recorded("Claire Martin", None).await?;
    let mistyped = ctx.recorded("Clare Martin", None).await?;
    for day in 1..=14 {
        ctx.add_procedure(&claire, day).await?;
    }
    ctx.add_procedure(&mistyped, 15).await?;
    let names = ("Claire Martin".to_string(), "Clare Martin".to_string());
    assert_eq!(
        ctx.pairs().await?,
        [(names.0, names.1, PairReason::CloseNames)]
    );

    ctx.names.merge(&claire.id, &mistyped.id).await?;

    assert_eq!(ctx.names_recorded().await?, ["Claire Martin"]);
    assert_eq!(ctx.procedures_of(&claire).await?, 15);
    Ok(())
}

#[tokio::test]
async fn pdu_s2_two_sisters_with_close_names() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let lea = ctx.recorded("Léa Moreau", None).await?;
    let lena = ctx.recorded("Léna Moreau", None).await?;
    assert_eq!(ctx.pairs().await?.len(), 1);

    ctx.names.dismiss(&lea.id, &lena.id).await?;

    assert!(ctx.pairs().await?.is_empty());
    assert_eq!(ctx.names_recorded().await?, ["Léa Moreau", "Léna Moreau"]);
    Ok(())
}

#[tokio::test]
async fn pdu_s3_close_names_two_different_ssns() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let emma = ctx.recorded("Emma Roux", Some(CLAIRE)).await?;

    let emmy = ctx.type_in("Emmy Roux", Some(OTHER), false).await?;

    assert!(ctx.pairs().await?.is_empty());
    let merged = ctx.names.merge(&emma.id, &emmy.id).await;
    assert!(matches!(
        merged,
        Err(PatientDuplicatesError::Task(
            PatientDuplicatesTask::NotACandidatePair
        ))
    ));
    Ok(())
}
