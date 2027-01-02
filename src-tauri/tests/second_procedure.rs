//! A patient's second procedure on one day is asked about before it is recorded
//! (`docs/spec/core/procedure-orchestration.md`, PRO-350 to PRO-352).

#[path = "common/bank.rs"]
mod bank;
use bank::{bank_entries, bank_links};

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        fund::{FundService, SqliteFundRepository},
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            Procedure, ProcedureError, ProcedureService, ProcedureTypeService,
            SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::procedure_orchestration::{
        CreateProcedureRequest, ProcedureOrchestrationError, ProcedureOrchestrationService,
        ProcedureOrchestrationTask,
    },
};
use sqlx::sqlite::SqlitePoolOptions;

struct Ctx {
    form: ProcedureOrchestrationService,
    patient_id: String,
    fund_id: String,
    type_id: String,
}

async fn build_ctx() -> anyhow::Result<Ctx> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let bus = Arc::new(EventBus::new());
    let fund_repo = Arc::new(SqliteFundRepository::new(pool.clone()));
    let patient_repo = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let type_repo = Arc::new(SqliteProcedureTypeRepository::new(pool.clone()));
    let patients = Arc::new(PatientService::new(patient_repo.clone(), bus.clone()));
    let patient = patients
        .create_patient(Some("Claire Exemple".to_string()), None)
        .await?;
    let fund = FundService::new(fund_repo.clone(), bus.clone())
        .create_fund("501".to_string(), "Mutuelle générale".to_string())
        .await?;
    let procedure_type = ProcedureTypeService::new(type_repo.clone(), bus.clone())
        .add_procedure_type("Consultation".to_string(), 0, None)
        .await?;
    Ok(Ctx {
        form: ProcedureOrchestrationService {
            context_procedure_service: Arc::new(ProcedureService::new(
                Arc::new(SqliteProcedureRepository::new(pool.clone())),
                bus.clone(),
            )),
            patient_repository: patient_repo,
            procedure_type_repository: type_repo,
            fund_repository: fund_repo,
            procedure_refund_repository: Arc::new(SqliteProcedureRefundRepository::new(
                pool.clone(),
            )),
            patient_service: patients,
            bank_entries: bank_entries(&pool, &bus),
            bank_links: bank_links(&pool),
            tracking: Arc::new(SqlxTransactionManager::new(pool)),
        },
        patient_id: patient.id,
        fund_id: fund.id,
        type_id: procedure_type.id,
    })
}

impl Ctx {
    /// The form's request for the patient, on that day of December.
    fn typed(&self, day: u32, billed_amount: i64) -> CreateProcedureRequest {
        CreateProcedureRequest {
            patient_id: self.patient_id.clone(),
            fund_id: Some(self.fund_id.clone()),
            procedure_type_id: self.type_id.clone(),
            procedure_date: NaiveDate::from_ymd_opt(2026, 12, day).expect("a valid date"),
            billed_amount,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            expected_payment_method: Default::default(),
            is_confirmed: false,
        }
    }

    async fn recorded(&self) -> anyhow::Result<Vec<Procedure>> {
        let listed = self.form.list_procedures().await?;
        Ok(listed.into_iter().map(|line| line.procedure).collect())
    }
}

#[tokio::test]
async fn pro_s12_the_same_procedure_typed_twice() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let first = ctx.form.create_procedure(ctx.typed(14, 45_000)).await?;

    let refused = ctx.form.create_procedure(ctx.typed(14, 45_000)).await;

    let Err(ProcedureOrchestrationError::Procedure(ProcedureError::DayAlreadyHasProcedure {
        recorded,
    })) = refused
    else {
        panic!("expected DayAlreadyHasProcedure, got {refused:?}");
    };
    assert_eq!(recorded, std::slice::from_ref(&first));
    assert_eq!(ctx.recorded().await?, [first]);
    Ok(())
}

#[tokio::test]
async fn pro_s13_two_real_procedures_on_one_day() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let first = ctx.form.create_procedure(ctx.typed(14, 60_000)).await?;

    let asked = ctx.form.create_procedure(ctx.typed(14, 38_000)).await;
    assert!(asked.is_err(), "asked, though the amount differs");
    let second = ctx
        .form
        .create_procedure(CreateProcedureRequest {
            fund_id: None,
            expected_payment_method: Default::default(),
            is_confirmed: true,
            ..ctx.typed(14, 38_000)
        })
        .await?;

    assert_eq!(ctx.recorded().await?, [first, second]);
    Ok(())
}

#[tokio::test]
async fn pro_s14_a_corrected_date_falls_on_a_day_already_recorded() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let on_the_10th = ctx.form.create_procedure(ctx.typed(10, 45_000)).await?;
    let mut corrected = ctx.form.create_procedure(ctx.typed(11, 45_000)).await?;

    corrected.procedure_date = on_the_10th.procedure_date;
    ctx.form.edit_procedure(corrected.clone()).await?;

    assert_eq!(ctx.recorded().await?, [on_the_10th, corrected]);
    Ok(())
}

#[tokio::test]
async fn pro_s15_the_day_of_a_refund() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    ctx.form.create_procedure(ctx.typed(20, -30_000)).await?;

    ctx.form.create_procedure(ctx.typed(20, 50_000)).await?;

    assert_eq!(ctx.recorded().await?.len(), 2);
    Ok(())
}

#[tokio::test]
async fn pro_256_an_unknown_fund_is_told_before_the_second_procedure() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    ctx.form.create_procedure(ctx.typed(14, 45_000)).await?;

    let refused = ctx
        .form
        .create_procedure(CreateProcedureRequest {
            fund_id: Some("unknown".to_string()),
            ..ctx.typed(14, 45_000)
        })
        .await;

    assert!(
        matches!(
            refused,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::FundNotFound { .. }
            ))
        ),
        "{refused:?}"
    );
    Ok(())
}
