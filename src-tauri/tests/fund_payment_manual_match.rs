//! Integration tests for the fund-payment manual-match flows.
//!
//! Covers the FPM-* rules wired through `FundPaymentManualManagementOrchestrator`:
//!
//! - FPM-200 (R3) — Required fields (fund + valid date)
//! - FPM-310 (R7) — Removing a procedure resets it to Created
//! - FPM-320 (R8) — Adding a Created procedure flips it to Reconciled
//! - FPM-330 (R9) — Update/delete rejected when a procedure is bank-reconciled
//! - FPM-400 (R11) — Deleting an unlocked group resets every associated procedure
//! - FPM-100/110 (R1/R2) — Picker shows current + available procedures filtered by fund
//!
//! Tests use the public service/orchestrator API end-to-end against an
//! in-memory SQLite. Where no test plays the wire itself, the bank-reconciliation
//! transition (FUND_PAYED) is applied via raw SQL.
use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        bank::{
            BankAccountService, BankEntryService, SqliteBankAccountRepository,
            SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
        },
        fund::{
            FundError, FundPaymentGroup, FundPaymentGroupInvalidReason, FundPaymentService,
            FundService, SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            ExpectedPaymentMethod, PaymentMethod, ProcedureService, ProcedureStatus,
            ProcedureTypeService, SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{
        event_bus::{EventBus, FundPaymentGroupUpdated, ProcedureUpdated},
        uow::SqlxTransactionManager,
    },
    use_cases::bank_manual_match::BankManualMatchOrchestrator,
    use_cases::fund_payment_manual_management::{
        FundPaymentGroupEdit, FundPaymentManualManagementError,
        FundPaymentManualManagementOrchestrator, FundPaymentManualManagementTask,
    },
};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

// ---------------------------------------------------------------------------
// Infrastructure helpers
// ---------------------------------------------------------------------------

struct Ctx {
    orchestrator: Arc<FundPaymentManualManagementOrchestrator>,
    procedure_service: Arc<ProcedureService>,
    fund_payment_service: Arc<FundPaymentService>,
    patient_id: String,
    fund_id: String,
    other_fund_id: String,
    proc_type_id: String,
    pool: SqlitePool,
    bus: Arc<EventBus>,
}

async fn build_ctx() -> Ctx {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("in-memory SQLite pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");

    let bus = Arc::new(EventBus::new());

    let fund_repo = Arc::new(SqliteFundRepository::new(pool.clone()));
    let fund_service = Arc::new(FundService::new(fund_repo, bus.clone()));

    let fp_repo = Arc::new(SqliteFundPaymentRepository::new(pool.clone()));
    let fund_payment_service = Arc::new(FundPaymentService::new(fp_repo, bus.clone()));

    let proc_repo = Arc::new(SqliteProcedureRepository::new(pool.clone()));
    let procedure_service = Arc::new(ProcedureService::new(proc_repo, bus.clone()));

    let patient_repo = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let patient_service = Arc::new(PatientService::new(patient_repo, bus.clone()));

    let pt_repo = Arc::new(SqliteProcedureTypeRepository::new(pool.clone()));
    let procedure_type_service = Arc::new(ProcedureTypeService::new(pt_repo, bus.clone()));

    let orchestrator = Arc::new(FundPaymentManualManagementOrchestrator::new(
        procedure_service.clone(),
        fund_service.clone(),
        fund_payment_service.clone(),
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    ));

    let patient = patient_service
        .create_patient(
            Some("Alice DUPONT".to_string()),
            Some("1234567890123".to_string()),
        )
        .await
        .expect("seed patient");
    let fund = fund_service
        .create_fund("93".to_string(), "CPAM n° 93".to_string())
        .await
        .expect("seed fund");
    let other_fund = fund_service
        .create_fund("75".to_string(), "CPAM n° 75".to_string())
        .await
        .expect("seed other fund");
    let pt = procedure_type_service
        .add_procedure_type("Consultation".to_string(), 100_000, None)
        .await
        .expect("seed procedure type");

    Ctx {
        orchestrator,
        procedure_service,
        fund_payment_service,
        patient_id: patient.id,
        fund_id: fund.id,
        other_fund_id: other_fund.id,
        proc_type_id: pt.id,
        pool,
        bus,
    }
}

async fn create_procedure(ctx: &Ctx, amount: i64, status: ProcedureStatus) -> String {
    procedure_of(ctx, Some(ctx.fund_id.clone()), amount, status).await
}

/// A procedure of this fund, or of none, on 2026-01-15.
async fn procedure_of(
    ctx: &Ctx,
    fund_id: Option<String>,
    amount: i64,
    status: ProcedureStatus,
) -> String {
    ctx.procedure_service
        .create_procedure(
            ctx.patient_id.clone(),
            fund_id,
            ctx.proc_type_id.clone(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount,
            PaymentMethod::None,
            None,
            None,
            None,
            status,
        )
        .await
        .expect("seed procedure")
        .id
}

/// A `Created` procedure of the group's fund, to be paid by cheque all the same.
async fn to_be_paid_by_cheque(ctx: &Ctx) -> anyhow::Result<String> {
    let id = create_procedure(ctx, 60_000, ProcedureStatus::Created).await;
    sqlx::query(r#"UPDATE "procedure" SET expected_payment_method = 'CHECK' WHERE id = ?"#)
        .bind(&id)
        .execute(&ctx.pool)
        .await?;
    Ok(id)
}

/// Promotes a procedure to `FUND_PAYED`, as a wire that settles its payment does
/// (FPM-010 Stage 2).
async fn mark_procedure_fund_payed(pool: &SqlitePool, proc_id: &str) {
    set_status(pool, proc_id, "FUND_PAYED").await;
    sqlx::query("UPDATE fund_payment_group SET status = 'BANK_PAYED'")
        .execute(pool)
        .await
        .expect("mark BANK_PAYED");
}

async fn set_status(pool: &SqlitePool, proc_id: &str, status: &str) {
    sqlx::query(r#"UPDATE "procedure" SET payment_status = ? WHERE id = ?"#)
        .bind(status)
        .bind(proc_id)
        .execute(pool)
        .await
        .expect("set status");
}

// ---------------------------------------------------------------------------
// FPM-200 (R3) — Required fields
// ---------------------------------------------------------------------------

/// FPM-200 — Creation succeeds with a fund, a valid date, and at least one
/// procedure; both procedures move to `Reconciled` and the group total
/// equals Σ billed_amount (FPM-210/R4).
#[tokio::test]
async fn manual_create_with_valid_inputs_creates_group_and_reconciles() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_a = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;
    let proc_b = create_procedure(&ctx, 40_000, ProcedureStatus::Created).await;

    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-20".to_string(),
            vec![proc_a.clone(), proc_b.clone()],
        )
        .await?;

    assert_eq!(group.total_amount, 100_000);
    assert_eq!(group.lines.len(), 2);

    let procs = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_a, proc_b])
        .await?;
    for p in &procs {
        assert!(matches!(p.payment_status, ProcedureStatus::Reconciled));
        // FPM-320 — Stage 1 reconciliation date matches the group's payment_date.
        assert_eq!(
            p.fund_reconciliation_date,
            Some(NaiveDate::from_ymd_opt(2026, 1, 20).unwrap())
        );
        // Stage 2 untouched — confirmed_payment_date stays None until a bank match.
        assert_eq!(p.confirmed_payment_date, None);
    }
    Ok(())
}

/// The reasons of a form refusal, or a panic naming what came instead.
fn refused<T: std::fmt::Debug>(
    result: Result<T, FundPaymentManualManagementError>,
) -> Vec<FundPaymentGroupInvalidReason> {
    match result {
        Err(FundPaymentManualManagementError::Fund(FundError::FundPaymentGroupInvalid {
            reasons,
        })) => reasons,
        other => panic!("expected FundPaymentGroupInvalid, got {other:?}"),
    }
}

/// The group an edit wrote, or a panic naming what came instead.
fn written(edit: FundPaymentGroupEdit) -> FundPaymentGroup {
    match edit {
        FundPaymentGroupEdit::Updated { group } => group,
        FundPaymentGroupEdit::Unchanged => panic!("expected Updated, got Unchanged"),
    }
}

/// FPM-200b — A creation with nothing filled is refused for the fund, the
/// date and the selection in one answer, and nothing is written.
#[tokio::test]
async fn fpm_200b_an_empty_creation_is_refused_for_every_field_at_once() -> anyhow::Result<()> {
    let ctx = build_ctx().await;

    let reasons = refused(
        ctx.orchestrator
            .create_group(String::new(), "  ".to_string(), vec![])
            .await,
    );

    assert_eq!(
        reasons,
        vec![
            FundPaymentGroupInvalidReason::FundMissing,
            FundPaymentGroupInvalidReason::DateMissing,
            FundPaymentGroupInvalidReason::NothingSelected,
        ]
    );
    assert!(ctx.fund_payment_service.read_all_groups().await?.is_empty());
    Ok(())
}

/// FPM-200 — A fund set back to none, or a date cleared, is refused alone under
/// its field; nothing is created.
#[tokio::test]
async fn fpm_200_a_missing_fund_or_date_is_refused_alone() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_id = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;

    let no_fund = refused(
        ctx.orchestrator
            .create_group(
                String::new(),
                "2026-11-20".to_string(),
                vec![proc_id.clone()],
            )
            .await,
    );
    let no_date = refused(
        ctx.orchestrator
            .create_group(ctx.fund_id.clone(), String::new(), vec![proc_id])
            .await,
    );

    assert_eq!(no_fund, vec![FundPaymentGroupInvalidReason::FundMissing]);
    assert_eq!(no_date, vec![FundPaymentGroupInvalidReason::DateMissing]);
    assert!(ctx.fund_payment_service.read_all_groups().await?.is_empty());
    Ok(())
}

/// FPM-200d — A date February does not have is refused under the date; the
/// selected procedure stays `Created`.
#[tokio::test]
async fn fpm_200d_a_date_that_does_not_exist_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_id = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;

    let reasons = refused(
        ctx.orchestrator
            .create_group(
                ctx.fund_id.clone(),
                "2026-02-31".to_string(),
                vec![proc_id.clone()],
            )
            .await,
    );

    assert_eq!(reasons, vec![FundPaymentGroupInvalidReason::DateInvalid]);
    let procs = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_id])
        .await?;
    assert!(matches!(procs[0].payment_status, ProcedureStatus::Created));
    assert!(ctx.fund_payment_service.read_all_groups().await?.is_empty());
    Ok(())
}

/// FPM-200 — A month or a day of one digit is accepted and kept as
/// `YYYY-MM-DD`.
#[tokio::test]
async fn fpm_200_a_one_digit_month_and_day_are_kept_in_full() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_id = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;

    let group = ctx
        .orchestrator
        .create_group(ctx.fund_id.clone(), "2026-3-5".to_string(), vec![proc_id])
        .await?;

    assert_eq!(
        group.payment_date,
        NaiveDate::from_ymd_opt(2026, 3, 5).unwrap()
    );
    Ok(())
}

/// A stored group of two procedures to edit, dated 2026-01-15.
async fn seeded_group(ctx: &Ctx) -> anyhow::Result<(FundPaymentGroup, String, String)> {
    let proc_a = create_procedure(ctx, 60_000, ProcedureStatus::Created).await;
    let proc_b = create_procedure(ctx, 40_000, ProcedureStatus::Created).await;
    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-15".to_string(),
            vec![proc_a.clone(), proc_b.clone()],
        )
        .await?;
    Ok((group, proc_a, proc_b))
}

/// FPM-300Aa — An edit with its date cleared is refused under the date; the
/// group stays as it was.
#[tokio::test]
async fn fpm_300aa_an_edit_without_a_date_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;

    let reasons = refused(
        ctx.orchestrator
            .update_group(group.id.clone(), String::new(), vec![proc_a, proc_b])
            .await,
    );

    assert_eq!(reasons, vec![FundPaymentGroupInvalidReason::DateMissing]);
    let stored = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("group kept");
    assert_eq!(
        stored.payment_date,
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap()
    );
    Ok(())
}

/// FPM-300Ab — An edit with every procedure unticked is refused under the
/// list; both procedures stay in the group, `Reconciled`.
#[tokio::test]
async fn fpm_300ab_an_edit_with_nothing_selected_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;

    let reasons = refused(
        ctx.orchestrator
            .update_group(group.id.clone(), "2026-01-15".to_string(), vec![])
            .await,
    );

    assert_eq!(
        reasons,
        vec![FundPaymentGroupInvalidReason::NothingSelected]
    );
    let stored = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("group kept");
    assert_eq!(stored.lines.len(), 2);
    let procs = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_a, proc_b])
        .await?;
    assert!(procs
        .iter()
        .all(|p| matches!(p.payment_status, ProcedureStatus::Reconciled)));
    Ok(())
}

/// FPM-300A — An edit to a date that does not exist is refused under the
/// date; the group keeps its date.
#[tokio::test]
async fn fpm_300a_an_edit_to_a_date_that_does_not_exist_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;

    let reasons = refused(
        ctx.orchestrator
            .update_group(
                group.id.clone(),
                "2026-02-31".to_string(),
                vec![proc_a.clone(), proc_b.clone()],
            )
            .await,
    );

    assert_eq!(reasons, vec![FundPaymentGroupInvalidReason::DateInvalid]);
    let stored = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("group kept");
    assert_eq!(
        stored.payment_date,
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap()
    );
    let procs = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_a, proc_b])
        .await?;
    assert!(procs
        .iter()
        .all(|p| matches!(p.payment_status, ProcedureStatus::Reconciled)));
    Ok(())
}

/// FPM-300A — An edit with no date and nothing selected is refused for both
/// at once; the group keeps its date and its two procedures, `Reconciled`.
#[tokio::test]
async fn fpm_300a_an_edit_without_a_date_or_a_procedure_is_refused_for_both() -> anyhow::Result<()>
{
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;

    let reasons = refused(
        ctx.orchestrator
            .update_group(group.id.clone(), String::new(), vec![])
            .await,
    );

    assert_eq!(
        reasons,
        vec![
            FundPaymentGroupInvalidReason::DateMissing,
            FundPaymentGroupInvalidReason::NothingSelected,
        ]
    );
    let stored = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("group kept");
    assert_eq!(
        stored.payment_date,
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap()
    );
    assert_eq!(stored.lines.len(), 2);
    let procs = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_a, proc_b])
        .await?;
    assert!(procs
        .iter()
        .all(|p| matches!(p.payment_status, ProcedureStatus::Reconciled)));
    Ok(())
}

/// FPM-300Ba, FPM-300Bb — An edit with the same date and the same procedures,
/// in another order and with a one-digit month and day, is answered
/// unchanged: no event is published.
#[tokio::test]
async fn fpm_300b_an_edit_that_changes_nothing_is_answered_unchanged() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;
    let mut procedures_changed = ctx.bus.subscribe::<ProcedureUpdated>().unwrap();
    let mut groups_changed = ctx.bus.subscribe::<FundPaymentGroupUpdated>().unwrap();

    let same = ctx
        .orchestrator
        .update_group(
            group.id.clone(),
            "2026-01-15".to_string(),
            vec![proc_a.clone(), proc_b.clone()],
        )
        .await?;
    let reordered = ctx
        .orchestrator
        .update_group(
            group.id.clone(),
            "2026-1-15".to_string(),
            vec![proc_b, proc_a],
        )
        .await?;

    assert!(matches!(same, FundPaymentGroupEdit::Unchanged));
    assert!(matches!(reordered, FundPaymentGroupEdit::Unchanged));
    assert!(
        procedures_changed.try_recv().is_err(),
        "no ProcedureUpdated"
    );
    assert!(
        groups_changed.try_recv().is_err(),
        "no FundPaymentGroupUpdated"
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// FPM-310 (R7) / FPM-320 (R8) — Membership transitions
// ---------------------------------------------------------------------------

/// FPM-310 — Removing a procedure reverts it to `Created`, clears
/// `fund_reconciliation_date` + `paid_amount`, and recomputes
/// the group total. The retained procedure keeps its `Reconciled` state.
#[tokio::test]
async fn manual_update_remove_reverts_procedure_to_created() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_a = create_procedure(&ctx, 70_000, ProcedureStatus::Created).await;
    let proc_b = create_procedure(&ctx, 30_000, ProcedureStatus::Created).await;

    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-15".to_string(),
            vec![proc_a.clone(), proc_b.clone()],
        )
        .await?;

    let updated = ctx
        .orchestrator
        .update_group(
            group.id.clone(),
            "2026-01-15".to_string(),
            vec![proc_a.clone()],
        )
        .await
        .map(written)?;

    assert_eq!(updated.total_amount, 70_000, "group total recomputed (R4)");

    let reloaded = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("group still present");
    assert_eq!(reloaded.lines.len(), 1);
    assert_eq!(reloaded.lines[0].procedure_id, proc_a);

    let removed = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_b])
        .await?;
    assert!(matches!(
        removed[0].payment_status,
        ProcedureStatus::Created
    ));
    // FPM-310 clears Stage 1 reconciliation data on removal.
    assert_eq!(removed[0].fund_reconciliation_date, None);
    assert_eq!(removed[0].paid_amount, None);

    let kept = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_a])
        .await?;
    assert!(matches!(
        kept[0].payment_status,
        ProcedureStatus::Reconciled
    ));
    // Kept procedure still has Stage 1 reconciliation data.
    assert!(kept[0].fund_reconciliation_date.is_some());
    assert!(kept[0].paid_amount.is_some());
    Ok(())
}

/// FPM-320 — Adding a `Created` procedure flips it to `Reconciled`, sets
/// `fund_reconciliation_date` to the group's payment date, and sets
/// `paid_amount` to its `billed_amount`.
#[tokio::test]
async fn manual_update_add_flips_procedure_to_reconciled() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_existing = create_procedure(&ctx, 50_000, ProcedureStatus::Created).await;
    let proc_new = create_procedure(&ctx, 25_000, ProcedureStatus::Created).await;

    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-15".to_string(),
            vec![proc_existing.clone()],
        )
        .await?;

    let updated = ctx
        .orchestrator
        .update_group(
            group.id.clone(),
            "2026-01-20".to_string(),
            vec![proc_existing, proc_new.clone()],
        )
        .await
        .map(written)?;

    assert_eq!(updated.total_amount, 75_000, "group total recomputed (R4)");

    let reloaded = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("group still present");
    assert_eq!(reloaded.lines.len(), 2);

    let added = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_new])
        .await?;
    assert!(matches!(
        added[0].payment_status,
        ProcedureStatus::Reconciled
    ));
    // FPM-320 — added procedure picks up Stage 1 fund_reconciliation_date.
    assert_eq!(
        added[0].fund_reconciliation_date,
        Some(NaiveDate::from_ymd_opt(2026, 1, 20).unwrap())
    );
    assert_eq!(added[0].confirmed_payment_date, None);
    assert_eq!(added[0].paid_amount, Some(25_000));
    Ok(())
}

// ---------------------------------------------------------------------------
// FPM-330 (R9) — Lock after bank reconciliation
// ---------------------------------------------------------------------------

/// FPM-330 — Update is rejected when any procedure in the group has been
/// reconciled at the bank level (`FundPaid`).
#[tokio::test]
async fn manual_update_locked_group_is_rejected() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_id = create_procedure(&ctx, 100_000, ProcedureStatus::Created).await;
    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-15".to_string(),
            vec![proc_id.clone()],
        )
        .await?;

    mark_procedure_fund_payed(&ctx.pool, &proc_id).await;

    let result = ctx
        .orchestrator
        .update_group(group.id, "2026-01-15".to_string(), vec![proc_id.clone()])
        .await;

    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("bank-reconciled"));
    Ok(())
}

/// FPM-330 — Delete is rejected when any procedure in the group has been
/// reconciled at the bank level (`FundPaid`).
#[tokio::test]
async fn manual_delete_locked_group_is_rejected() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_id = create_procedure(&ctx, 100_000, ProcedureStatus::Created).await;
    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-15".to_string(),
            vec![proc_id.clone()],
        )
        .await?;

    mark_procedure_fund_payed(&ctx.pool, &proc_id).await;

    let result = ctx.orchestrator.delete_group_with_cleanup(&group.id).await;

    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("bank-reconciled"));
    Ok(())
}

// ---------------------------------------------------------------------------
// FPM-400 (R11) — Delete resets procedures
// ---------------------------------------------------------------------------

/// FPM-400 — Deleting an unlocked group resets every associated procedure
/// to `Created` and clears `fund_reconciliation_date` + `paid_amount`.
/// The group and its lines are really deleted.
#[tokio::test]
async fn manual_delete_unlocked_group_resets_all_procedures() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_a = create_procedure(&ctx, 40_000, ProcedureStatus::Created).await;
    let proc_b = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;

    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-15".to_string(),
            vec![proc_a.clone(), proc_b.clone()],
        )
        .await?;

    ctx.orchestrator
        .delete_group_with_cleanup(&group.id)
        .await?;

    let procedures = ctx
        .procedure_service
        .read_procedures_by_ids(vec![proc_a, proc_b])
        .await?;
    assert_eq!(procedures.len(), 2);
    for p in &procedures {
        assert!(matches!(p.payment_status, ProcedureStatus::Created));
        // FPM-400 — Stage 1 reconciliation data cleared.
        assert_eq!(p.fund_reconciliation_date, None);
        assert_eq!(p.paid_amount, None);
    }

    let group_after = ctx.fund_payment_service.read_group(&group.id).await?;
    assert!(group_after.is_none(), "group should be gone after cleanup");
    let groups: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fund_payment_group WHERE id = ?")
        .bind(&group.id)
        .fetch_one(&ctx.pool)
        .await?;
    assert_eq!(groups, 0, "the group row is really deleted");

    // FPM-400 — the lines are really deleted.
    let lines: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fund_payment_line")
        .fetch_one(&ctx.pool)
        .await?;
    assert_eq!(lines, 0);
    Ok(())
}

// ---------------------------------------------------------------------------
// FPM-100 / FPM-110 (R1/R2) — Picker shows current + available
// ---------------------------------------------------------------------------

/// FPM-100, FPM-110, FPM-550 — `get_group_edit_data` returns (current, available):
/// current is the procedures already in the group; available is the
/// `Created` procedures for the same fund whose date ≤ group payment_date,
/// minus those already in the group.
#[tokio::test]
async fn fpm_550_edit_data_returns_current_and_available_for_fund() -> anyhow::Result<()> {
    let ctx = build_ctx().await;

    let proc_in_group = create_procedure(&ctx, 50_000, ProcedureStatus::Created).await;
    let proc_available = create_procedure(&ctx, 30_000, ProcedureStatus::Created).await;
    let of_another_fund = Some(ctx.other_fund_id.clone());
    procedure_of(&ctx, of_another_fund, 30_000, ProcedureStatus::Created).await;
    create_procedure(&ctx, 30_000, ProcedureStatus::Reconciled).await;
    to_be_paid_by_cheque(&ctx).await?;
    let later = create_procedure(&ctx, 30_000, ProcedureStatus::Created).await;
    sqlx::query(r#"UPDATE "procedure" SET procedure_date = '2026-01-16' WHERE id = ?"#)
        .bind(&later)
        .execute(&ctx.pool)
        .await?;
    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-15".to_string(),
            vec![proc_in_group.clone()],
        )
        .await?;

    let (current, available) = ctx.orchestrator.get_group_edit_data(&group.id).await?;

    assert_eq!(current.len(), 1);
    assert_eq!(current[0].id, proc_in_group);
    let available: Vec<&str> = available.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(available, [proc_available.as_str()]);
    Ok(())
}

/// FPM-S7 — one to be paid by cheque joins the fund's payment once the fund is to pay it.
#[tokio::test]
async fn fpm_s7_a_procedure_joins_the_payment_once_the_fund_is_to_pay_it() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let id = to_be_paid_by_cheque(&ctx).await?;
    let pay = || {
        ctx.orchestrator.create_group(
            ctx.fund_id.clone(),
            "2026-01-15".to_string(),
            vec![id.clone()],
        )
    };
    assert!(pay().await.is_err());

    let procedure = ctx.procedure_service.read_procedure(&id).await?;
    let procedure = procedure.expect("the procedure is stored");
    ctx.procedure_service
        .update_procedure(procedure.expecting(ExpectedPaymentMethod::Fund))
        .await?;
    let group = pay().await?;

    let (held, _) = ctx.orchestrator.get_group_edit_data(&group.id).await?;
    assert_eq!(held.iter().map(|p| &p.id).collect::<Vec<_>>(), [&id]);
    Ok(())
}

// ---------------------------------------------------------------------------
// REF-240 (#355) — a refund's group is not deleted directly
// ---------------------------------------------------------------------------

/// REF-240 — the delete use case itself refuses a refund's group (its origin,
/// set at creation), whoever calls it; the group stays.
#[tokio::test]
async fn ref_240_manual_delete_of_a_refund_group_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_id = create_procedure(&ctx, 56_000, ProcedureStatus::Created).await;
    let group = FundPaymentGroup::refund(
        ctx.fund_id.clone(),
        NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        56_000,
        proc_id,
    )?;
    SqliteFundPaymentRepository::insert_group_in(&mut *ctx.pool.acquire().await?, &group).await?;

    let result = ctx.orchestrator.delete_group_with_cleanup(&group.id).await;

    assert!(
        matches!(
            result,
            Err(FundPaymentManualManagementError::Fund(
                FundError::RefundGroupProtected
            ))
        ),
        "got: {result:?}"
    );
    assert!(ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .is_some());
    Ok(())
}

// ---------------------------------------------------------------------------
// FPM-120, FPM-121, FPM-122 — what a group may hold (#548)
// ---------------------------------------------------------------------------

fn procedure_refused() -> Vec<FundPaymentGroupInvalidReason> {
    vec![FundPaymentGroupInvalidReason::ProcedureRefused]
}

async fn status_of(ctx: &Ctx, id: &str) -> anyhow::Result<ProcedureStatus> {
    let read = ctx
        .procedure_service
        .read_procedures_by_ids(vec![id.to_string()])
        .await?;
    Ok(read[0].payment_status)
}

/// FPM-120 — A creation is refused for an unknown procedure, one not `Created`,
/// one of another fund or of none, and one given twice; nothing is written.
#[tokio::test]
async fn fpm_120_a_creation_refuses_a_procedure_it_cannot_hold() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let good = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;
    let reconciled = create_procedure(&ctx, 60_000, ProcedureStatus::Reconciled).await;
    let other_fund = procedure_of(
        &ctx,
        Some(ctx.other_fund_id.clone()),
        60_000,
        ProcedureStatus::Created,
    )
    .await;
    let no_fund = procedure_of(&ctx, None, 60_000, ProcedureStatus::Created).await;
    let by_cheque = to_be_paid_by_cheque(&ctx).await?;

    for (case, extra) in [
        ("unknown", "gone".to_string()),
        ("not Created", reconciled),
        ("another fund's", other_fund),
        ("no fund's", no_fund),
        ("to be paid by cheque", by_cheque),
        ("given twice", good.clone()),
    ] {
        let answer = ctx
            .orchestrator
            .create_group(
                ctx.fund_id.clone(),
                "2026-01-20".to_string(),
                vec![good.clone(), extra],
            )
            .await;
        assert_eq!(refused(answer), procedure_refused(), "{case}");
    }
    assert!(ctx.fund_payment_service.read_all_groups().await?.is_empty());
    assert_eq!(status_of(&ctx, &good).await?, ProcedureStatus::Created);
    Ok(())
}

/// FPM-120 — The procedures' refusal comes in the same answer as the form's.
#[tokio::test]
async fn fpm_120_the_procedures_are_refused_with_the_date() -> anyhow::Result<()> {
    let ctx = build_ctx().await;

    let answer = ctx
        .orchestrator
        .create_group(ctx.fund_id.clone(), String::new(), vec!["gone".to_string()])
        .await;

    assert_eq!(
        refused(answer),
        vec![
            FundPaymentGroupInvalidReason::DateMissing,
            FundPaymentGroupInvalidReason::ProcedureRefused,
        ]
    );
    Ok(())
}

/// FPM-120 — An edit is refused for a procedure it adds that the group cannot
/// hold, and for a kept one given twice; the group and its procedures stay.
#[tokio::test]
async fn fpm_120_an_edit_refuses_a_procedure_it_cannot_hold() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;
    let reconciled = create_procedure(&ctx, 60_000, ProcedureStatus::Reconciled).await;
    let other_fund = procedure_of(
        &ctx,
        Some(ctx.other_fund_id.clone()),
        60_000,
        ProcedureStatus::Created,
    )
    .await;

    let no_fund = procedure_of(&ctx, None, 60_000, ProcedureStatus::Created).await;
    let by_cheque = to_be_paid_by_cheque(&ctx).await?;

    for (case, extra) in [
        ("unknown", "gone".to_string()),
        ("not Created", reconciled),
        ("another fund's", other_fund),
        ("of no fund", no_fund),
        ("to be paid by cheque", by_cheque),
        ("kept twice", proc_a.clone()),
    ] {
        let answer = ctx
            .orchestrator
            .update_group(
                group.id.clone(),
                "2026-01-20".to_string(),
                vec![proc_a.clone(), proc_b.clone(), extra],
            )
            .await;
        assert_eq!(refused(answer), procedure_refused(), "{case}");
    }
    let stored = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("kept");
    assert_eq!(stored.payment_date, group.payment_date);
    assert_eq!(stored.lines.len(), 2);
    Ok(())
}

/// FPM-121, FPM-200 — An unknown fund is refused as missing, and the
/// procedures' fund is not judged against it; an unknown procedure still is.
#[tokio::test]
async fn fpm_121_with_no_fund_to_compare_the_procedures_fund_is_not_judged() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let good = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;

    let unknown_fund = ctx
        .orchestrator
        .create_group(
            "no-such-fund".to_string(),
            "2026-01-20".to_string(),
            vec![good],
        )
        .await;
    let and_unknown_procedure = ctx
        .orchestrator
        .create_group(
            String::new(),
            "2026-01-20".to_string(),
            vec!["gone".to_string()],
        )
        .await;

    assert_eq!(
        refused(unknown_fund),
        vec![FundPaymentGroupInvalidReason::FundMissing]
    );
    assert_eq!(
        refused(and_unknown_procedure),
        vec![
            FundPaymentGroupInvalidReason::FundMissing,
            FundPaymentGroupInvalidReason::ProcedureRefused,
        ]
    );
    Ok(())
}

/// FPM-122 — A procedure dated after the group's payment date is not refused.
#[tokio::test]
async fn fpm_122_a_procedure_after_the_payment_date_is_accepted() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_id = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;

    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-10".to_string(),
            vec![proc_id.clone()],
        )
        .await?;
    assert_eq!(group.lines.len(), 1);

    let added = create_procedure(&ctx, 30_000, ProcedureStatus::Created).await;
    let edit = ctx
        .orchestrator
        .update_group(group.id, "2026-01-10".to_string(), vec![proc_id, added])
        .await?;
    assert!(matches!(edit, FundPaymentGroupEdit::Updated { ref group } if group.lines.len() == 2));
    Ok(())
}

// ---------------------------------------------------------------------------
// FPM-330, FPM-340 — the lock follows the group's status (#548, #620)
// ---------------------------------------------------------------------------

/// FPM-330 — A bank-paid group whose procedures are all overpaid is locked:
/// neither edited nor deleted.
#[tokio::test]
async fn fpm_330_a_bank_paid_group_of_overpaid_procedures_is_locked() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;
    mark_procedure_fund_payed(&ctx.pool, &proc_a).await;
    set_status(&ctx.pool, &proc_a, "OVERPAID").await;
    set_status(&ctx.pool, &proc_b, "OVERPAID").await;

    let edit = ctx
        .orchestrator
        .update_group(group.id.clone(), "2026-01-20".to_string(), vec![proc_a])
        .await;
    let delete = ctx.orchestrator.delete_group_with_cleanup(&group.id).await;

    for answer in [edit.map(|_| ()), delete] {
        assert!(
            matches!(
                answer,
                Err(FundPaymentManualManagementError::Task(
                    FundPaymentManualManagementTask::GroupLocked
                ))
            ),
            "got: {answer:?}"
        );
    }
    Ok(())
}

/// FPM-S6 — A payment the bank has received is read whole (FPM-350) and not edited, then
/// is edited again once its wire is deleted.
#[tokio::test]
async fn fpm_s6_a_payment_the_bank_has_received_is_read_only() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;
    let account_repo = Arc::new(SqliteBankAccountRepository::new(ctx.pool.clone()));
    let account = BankAccountService::new(account_repo.clone(), ctx.bus.clone())
        .create_account("Compte courant".to_string(), None)
        .await?;
    let wires = BankManualMatchOrchestrator::new(
        Arc::new(BankEntryService::new(
            Arc::new(SqliteBankEntryRepository::new(ctx.pool.clone())),
            account_repo,
            ctx.bus.clone(),
        )),
        Arc::new(SqliteBankEntryLinkRepository::new(ctx.pool.clone())),
        ctx.fund_payment_service.clone(),
        ctx.procedure_service.clone(),
        Arc::new(SqlxTransactionManager::new(ctx.pool.clone())),
    );
    let remove_one = || {
        ctx.orchestrator.update_group(
            group.id.clone(),
            "2026-01-15".to_string(),
            vec![proc_a.clone()],
        )
    };

    let wire = wires
        .create_fund_transfer(account.id, "2026-01-20".to_string(), vec![group.id.clone()])
        .await?;
    let received = ctx.fund_payment_service.read_group(&group.id).await?;
    let received = received.expect("the payment");
    let (listed, _) = ctx.orchestrator.get_group_edit_data(&group.id).await?;
    let refused = remove_one().await;

    assert!(received.is_locked);
    assert_eq!(received.fund_id, ctx.fund_id);
    assert_eq!(received.payment_date, group.payment_date);
    assert_eq!(received.total_amount, 100_000);
    let mut listed: Vec<String> = listed.into_iter().map(|p| p.id).collect();
    listed.sort();
    let mut expected = vec![proc_a.clone(), proc_b];
    expected.sort();
    assert_eq!(listed, expected);
    assert!(
        matches!(
            refused,
            Err(FundPaymentManualManagementError::Task(
                FundPaymentManualManagementTask::GroupLocked
            ))
        ),
        "{refused:?}"
    );

    wires.delete_fund_transfer(wire.transfer_id).await?;
    let edited = remove_one().await?;

    assert!(matches!(edited, FundPaymentGroupEdit::Updated { .. }));
    Ok(())
}

/// FPM-220 — Two payments of one fund on one date are two payments.
#[tokio::test]
async fn fpm_220_a_fund_pays_twice_on_one_date() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (first, ..) = seeded_group(&ctx).await?;
    let (second, ..) = seeded_group(&ctx).await?;

    assert_eq!(first.fund_id, second.fund_id);
    assert_eq!(first.payment_date, second.payment_date);
    assert_eq!(ctx.fund_payment_service.read_all_groups().await?.len(), 2);
    Ok(())
}

// ---------------------------------------------------------------------------
// ADR-003 — each write is one unit of work (#548)
// ---------------------------------------------------------------------------

/// A trigger that makes the last write of a step fail.
async fn fail_on(pool: &SqlitePool, when: &str) {
    let sql = format!(
        "CREATE TRIGGER fail_here {when} BEGIN SELECT RAISE(ABORT, 'refused by the test'); END"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(pool)
        .await
        .expect("trigger");
}

/// ADR-003 — A creation whose group cannot be written leaves its procedures
/// `Created`.
#[tokio::test]
async fn adr_003_a_creation_that_fails_writes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let proc_id = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;
    fail_on(&ctx.pool, "AFTER UPDATE ON \"procedure\"").await;

    let answer = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-20".to_string(),
            vec![proc_id.clone()],
        )
        .await;

    assert!(answer.is_err());
    assert!(ctx.fund_payment_service.read_all_groups().await?.is_empty());
    assert_eq!(status_of(&ctx, &proc_id).await?, ProcedureStatus::Created);
    Ok(())
}

/// ADR-003 — An edit whose new lines cannot be written leaves the removed
/// procedure in the group, `Reconciled`.
#[tokio::test]
async fn adr_003_an_edit_that_fails_writes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;
    fail_on(&ctx.pool, "AFTER INSERT ON fund_payment_line").await;

    let answer = ctx
        .orchestrator
        .update_group(group.id.clone(), "2026-01-15".to_string(), vec![proc_a])
        .await;

    assert!(answer.is_err());
    assert_eq!(status_of(&ctx, &proc_b).await?, ProcedureStatus::Reconciled);
    let stored = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("kept");
    assert_eq!(stored.lines.len(), 2);
    Ok(())
}

/// ADR-003 — A deletion whose group cannot be deleted leaves its procedures
/// `Reconciled` and its lines in place.
#[tokio::test]
async fn adr_003_a_deletion_that_fails_writes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, _) = seeded_group(&ctx).await?;
    fail_on(&ctx.pool, "BEFORE DELETE ON fund_payment_group").await;

    let answer = ctx.orchestrator.delete_group_with_cleanup(&group.id).await;

    assert!(answer.is_err());
    assert_eq!(status_of(&ctx, &proc_a).await?, ProcedureStatus::Reconciled);
    let stored = ctx
        .fund_payment_service
        .read_group(&group.id)
        .await?
        .expect("kept");
    assert_eq!(stored.lines.len(), 2);
    Ok(())
}

/// An unknown group is answered `PaymentGroupNotFound` by the edit data, the
/// edit and the deletion, not a panic or a database error.
#[tokio::test]
async fn an_unknown_group_is_not_found() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let not_found = |e: FundPaymentManualManagementError| {
        matches!(
            e,
            FundPaymentManualManagementError::Fund(FundError::PaymentGroupNotFound { .. })
        )
    };

    let data = ctx.orchestrator.get_group_edit_data("gone").await;
    assert!(data.is_err_and(not_found));
    let edit = ctx
        .orchestrator
        .update_group("gone".into(), "2026-01-15".into(), vec!["p".into()])
        .await;
    assert!(edit.is_err_and(not_found));
    let deletion = ctx.orchestrator.delete_group_with_cleanup("gone").await;
    assert!(deletion.is_err_and(not_found));
    Ok(())
}

/// A payment of 25.00 for a procedure billed 25.50, the difference disputed, as a fund
/// statement leaves it.
async fn disputed_group(ctx: &Ctx) -> anyhow::Result<(FundPaymentGroup, String)> {
    let procedure = create_procedure(ctx, 25_500, ProcedureStatus::Created).await;
    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-10-05".to_string(),
            vec![procedure.clone()],
        )
        .await?;
    sqlx::query("UPDATE fund_payment_group SET total_amount = 25000 WHERE id = ?")
        .bind(&group.id)
        .execute(&ctx.pool)
        .await?;
    sqlx::query(r#"UPDATE "procedure" SET paid_amount = 25000 WHERE id = ?"#)
        .bind(&procedure)
        .execute(&ctx.pool)
        .await?;
    set_status(&ctx.pool, &procedure, "PARTIALLY_RECONCILED").await;
    Ok((group, procedure))
}

async fn stored_total(ctx: &Ctx, group_id: &str) -> anyhow::Result<i64> {
    let stored = ctx.fund_payment_service.read_group(group_id).await?;
    Ok(stored.expect("the group is stored").total_amount)
}

async fn reconciled_on(ctx: &Ctx, id: &str) -> anyhow::Result<Option<NaiveDate>> {
    Ok(
        sqlx::query_scalar(r#"SELECT fund_reconciliation_date FROM "procedure" WHERE id = ?"#)
            .bind(id)
            .fetch_one(&ctx.pool)
            .await?,
    )
}

/// FPM-S2 — the procedures a group keeps take its corrected date.
#[tokio::test]
async fn fpm_s2_a_date_change_reaches_the_procedures_kept() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, proc_a, proc_b) = seeded_group(&ctx).await?;

    ctx.orchestrator
        .update_group(
            group.id.clone(),
            "2026-01-13".to_string(),
            vec![proc_a.clone(), proc_b.clone()],
        )
        .await?;

    let corrected = NaiveDate::from_ymd_opt(2026, 1, 13);
    assert_eq!(reconciled_on(&ctx, &proc_a).await?, corrected);
    assert_eq!(reconciled_on(&ctx, &proc_b).await?, corrected);
    Ok(())
}

/// FPM-S3 — a disputed difference stays when the date alone changes.
#[tokio::test]
async fn fpm_s3_a_date_change_keeps_what_the_fund_paid() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, disputed) = disputed_group(&ctx).await?;

    ctx.orchestrator
        .update_group(
            group.id.clone(),
            "2026-10-03".to_string(),
            vec![disputed.clone()],
        )
        .await?;

    assert_eq!(stored_total(&ctx, &group.id).await?, 25_000);
    assert_eq!(
        reconciled_on(&ctx, &disputed).await?,
        NaiveDate::from_ymd_opt(2026, 10, 3)
    );
    assert_eq!(
        status_of(&ctx, &disputed).await?,
        ProcedureStatus::PartiallyReconciled
    );
    Ok(())
}

/// FPM-S4, FPM-560 — a procedure added counts for its billed amount; taken out again, the total is
/// back. The disputed one taken out leaves the added one alone.
#[tokio::test]
async fn fpm_s4_an_added_procedure_joins_what_the_fund_paid() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group, disputed) = disputed_group(&ctx).await?;
    let added = create_procedure(&ctx, 30_000, ProcedureStatus::Created).await;

    for (procedures, total) in [
        (vec![disputed.clone(), added.clone()], 55_000),
        (vec![disputed.clone()], 25_000),
        (vec![disputed.clone(), added.clone()], 55_000),
        (vec![added.clone()], 30_000),
    ] {
        let shown = ctx
            .orchestrator
            .total_with(&group.id, procedures.clone())
            .await?;
        ctx.orchestrator
            .update_group(group.id.clone(), "2026-10-05".to_string(), procedures)
            .await?;
        assert_eq!(shown, total);
        assert_eq!(stored_total(&ctx, &group.id).await?, total);
    }
    Ok(())
}

/// FPM-S5 — an edit that would leave a total not above 0 is refused, nothing written.
#[tokio::test]
async fn fpm_s5_an_edit_to_a_negative_total_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let billed = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;
    let taken_back = create_procedure(&ctx, 20_000, ProcedureStatus::Created).await;
    sqlx::query(r#"UPDATE "procedure" SET billed_amount = -20000 WHERE id = ?"#)
        .bind(&taken_back)
        .execute(&ctx.pool)
        .await?;
    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-10-05".to_string(),
            vec![billed.clone(), taken_back.clone()],
        )
        .await?;

    let edit = ctx
        .orchestrator
        .update_group(
            group.id.clone(),
            "2026-10-05".to_string(),
            vec![taken_back.clone()],
        )
        .await;

    assert!(
        matches!(
            edit,
            Err(FundPaymentManualManagementError::Fund(
                FundError::TotalAmountNotPositive
            ))
        ),
        "{edit:?}"
    );
    assert_eq!(stored_total(&ctx, &group.id).await?, 40_000);
    assert_eq!(status_of(&ctx, &billed).await?, ProcedureStatus::Reconciled);
    Ok(())
}

/// The payments the dashboard counts in a year, as (month, total).
async fn payments_of(ctx: &Ctx, year: i32) -> anyhow::Result<Vec<(usize, i64)>> {
    let types = ProcedureTypeService::new(
        Arc::new(SqliteProcedureTypeRepository::new(ctx.pool.clone())),
        ctx.bus.clone(),
    );
    let metrics = ctx.procedure_service.read_yearly_metrics(&types).await?;
    Ok((metrics.years.iter())
        .filter(|figures| figures.year == year)
        .flat_map(|figures| (1..).zip(&figures.payments.months))
        .filter(|(_, month)| month.procedure_count > 0)
        .map(|(number, month)| (number, month.total))
        .collect())
}

/// A `Created` procedure an import gave a payment date, 2026-01-10, and no amount paid.
async fn imported_with_a_date(ctx: &Ctx) -> anyhow::Result<String> {
    let id = create_procedure(ctx, 30_000, ProcedureStatus::Created).await;
    sqlx::query(r#"UPDATE "procedure" SET confirmed_payment_date = '2026-01-10' WHERE id = ?"#)
        .bind(&id)
        .execute(&ctx.pool)
        .await?;
    Ok(id)
}

/// DSH-S3, FPM-320 — a payment announced counts for nothing before the bank entry, then at
/// the entry's date.
#[tokio::test]
async fn dsh_s3_an_announced_payment_is_not_a_payment_received() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let id = imported_with_a_date(&ctx).await?;

    ctx.orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-02-05".to_string(),
            vec![id.clone()],
        )
        .await?;
    assert_eq!(payments_of(&ctx, 2026).await?, []);

    let held = ctx
        .procedure_service
        .read_procedure(&id)
        .await?
        .expect("the procedure is stored");
    let wired = held.settle_by_fund_group(NaiveDate::from_ymd_opt(2026, 3, 2).unwrap())?;
    ctx.procedure_service.update_procedure(wired).await?;
    assert_eq!(payments_of(&ctx, 2026).await?, [(3, 30_000)]);
    Ok(())
}

/// FPM-310, FPM-400 — the date an import gave is not given back.
#[tokio::test]
async fn fpm_310_fpm_400_a_procedure_let_go_has_no_payment_date() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let taken_out = imported_with_a_date(&ctx).await?;
    let kept = imported_with_a_date(&ctx).await?;
    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-02-05".to_string(),
            vec![taken_out.clone(), kept.clone()],
        )
        .await?;

    ctx.orchestrator
        .update_group(
            group.id.clone(),
            "2026-02-05".to_string(),
            vec![kept.clone()],
        )
        .await?;
    ctx.orchestrator
        .delete_group_with_cleanup(&group.id)
        .await?;

    for id in [taken_out, kept] {
        let let_go = ctx.procedure_service.read_procedure(&id).await?;
        let let_go = let_go.expect("the procedure is stored");
        assert_eq!(let_go.payment_status, ProcedureStatus::Created);
        assert_eq!(let_go.confirmed_payment_date, None);
    }
    Ok(())
}

/// FPM-520 — the total shown while choosing is the one the new group gets.
#[tokio::test]
async fn fpm_520_the_total_of_a_choice_is_the_one_its_group_gets() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let first = create_procedure(&ctx, 60_000, ProcedureStatus::Created).await;
    let second = create_procedure(&ctx, 25_500, ProcedureStatus::Created).await;

    let shown = ctx
        .orchestrator
        .total_of_new(vec![first.clone(), second.clone()])
        .await?;
    assert_eq!(shown, 85_500);
    assert_eq!(ctx.orchestrator.total_of_new(Vec::new()).await?, 0);

    let group = ctx
        .orchestrator
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-20".to_string(),
            vec![first, second],
        )
        .await?;
    assert_eq!(group.total_amount, shown);
    Ok(())
}

/// FPM-361 — each group has its own period, from its earliest to its latest procedure.
#[tokio::test]
async fn fpm_361_a_group_covers_its_earliest_to_its_latest_procedure() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let mut ids = Vec::new();
    for date in ["2026-01-08", "2026-01-03", "2026-01-15", "2026-01-12"] {
        let id = create_procedure(&ctx, 10_000, ProcedureStatus::Created).await;
        sqlx::query(r#"UPDATE "procedure" SET procedure_date = ? WHERE id = ?"#)
            .bind(date)
            .bind(&id)
            .execute(&ctx.pool)
            .await?;
        ids.push(id);
    }
    let alone = ids.split_off(3);
    let mut expected = Vec::new();
    for (procedures, start, end) in [
        (ids, "2026-01-03", "2026-01-15"),
        (alone, "2026-01-12", "2026-01-12"),
    ] {
        let group = ctx
            .orchestrator
            .create_group(ctx.fund_id.clone(), "2026-01-20".to_string(), procedures)
            .await?;
        expected.push((group.id, start.to_string(), end.to_string()));
    }

    let mut periods: Vec<(String, String, String)> = ctx
        .orchestrator
        .care_periods()
        .await?
        .into_iter()
        .map(|p| (p.group_id, p.start.to_string(), p.end.to_string()))
        .collect();
    periods.sort();
    expected.sort();
    assert_eq!(periods, expected);
    Ok(())
}
