//! Integration tests for the overpayment cascade (`docs/spec/core/overpayment.md`),
//! against an in-memory SQLite database (#391): each step's writes are read
//! back, not only the command's `Ok`.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        bank::{
            BankAccountService, BankEntryLinkRepository, BankEntryService, BankEntryType,
            SqliteBankAccountRepository, SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
            CHECK_ACCOUNT_ID,
        },
        fund::{
            FundPaymentGroupStatus, FundPaymentService, FundService, GroupOrigin,
            SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            PaymentMethod, Procedure, ProcedureError, ProcedureRefund, ProcedureRefundRepository,
            ProcedureService, ProcedureStatus, ProcedureTypeService,
            SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::event_bus::{BankEntryUpdated, EventBus, FundPaymentGroupUpdated, ProcedureUpdated},
    shared::uow::SqlxTransactionManager,
    use_cases::bank_manual_match::BankManualMatchOrchestrator,
    use_cases::fund_payment_manual_management::{
        FundPaymentManualManagementError, FundPaymentManualManagementOrchestrator,
        FundPaymentManualManagementTask,
    },
    use_cases::overpayment::{
        error::{OverpaymentInvalidReason, OverpaymentTask},
        CreateOverpaymentRequest, OverpaymentError, OverpaymentOrchestrator,
    },
    use_cases::procedure_orchestration::{
        CreateProcedureRequest, ProcedureOrchestrationError, ProcedureOrchestrationService,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const BILLED: i64 = 56_000;

struct Ctx {
    orchestrator: OverpaymentOrchestrator,
    procedure_orchestration: ProcedureOrchestrationService,
    payments: FundPaymentManualManagementOrchestrator,
    wires: BankManualMatchOrchestrator,
    procedure_service: Arc<ProcedureService>,
    procedure_type_service: Arc<ProcedureTypeService>,
    fund_payment_service: Arc<FundPaymentService>,
    patient_service: Arc<PatientService>,
    bank_entry_service: Arc<BankEntryService>,
    link_repo: Arc<SqliteBankEntryLinkRepository>,
    refund_repo: Arc<SqliteProcedureRefundRepository>,
    source_id: String,
    patient_id: String,
    fund_id: String,
    proc_type_id: String,
    account_id: String,
    bus: Arc<EventBus>,
    pool: SqlitePool,
}

async fn build_ctx() -> Ctx {
    build_ctx_paid_as("FUND_PAYED").await
}

/// A context whose source procedure the fund paid, stored with `status`.
async fn build_ctx_paid_as(status: &str) -> Ctx {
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
    let fund_service = Arc::new(FundService::new(fund_repo.clone(), bus.clone()));
    let fund_payment_service = Arc::new(FundPaymentService::new(
        Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
        bus.clone(),
    ));
    let procedure_service = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(pool.clone())),
        bus.clone(),
    ));
    let patient_repo = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let patient_service = Arc::new(PatientService::new(patient_repo.clone(), bus.clone()));
    let procedure_type_repo = Arc::new(SqliteProcedureTypeRepository::new(pool.clone()));
    let procedure_type_service = Arc::new(ProcedureTypeService::new(
        procedure_type_repo.clone(),
        bus.clone(),
    ));
    let account_repo = Arc::new(SqliteBankAccountRepository::new(pool.clone()));
    let bank_account_service = Arc::new(BankAccountService::new(account_repo.clone(), bus.clone()));
    let bank_entry_service = Arc::new(BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        account_repo,
        bus.clone(),
    ));
    let link_repo = Arc::new(SqliteBankEntryLinkRepository::new(pool.clone()));
    let refund_repo = Arc::new(SqliteProcedureRefundRepository::new(pool.clone()));

    let orchestrator = OverpaymentOrchestrator::new(
        procedure_service.clone(),
        fund_service.clone(),
        fund_payment_service.clone(),
        bank_entry_service.clone(),
        bank_account_service.clone(),
        link_repo.clone(),
        refund_repo.clone(),
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    );
    let procedure_orchestration = ProcedureOrchestrationService {
        context_procedure_service: procedure_service.clone(),
        patient_repository: patient_repo,
        procedure_type_repository: procedure_type_repo,
        fund_repository: fund_repo,
        procedure_refund_repository: refund_repo.clone(),
        patient_service: patient_service.clone(),
        bank_entries: bank_entry_service.clone(),
        bank_links: link_repo.clone(),
        tracking: Arc::new(SqlxTransactionManager::new(pool.clone())),
    };

    let payments = FundPaymentManualManagementOrchestrator::new(
        procedure_service.clone(),
        fund_service.clone(),
        fund_payment_service.clone(),
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    );
    let wires = BankManualMatchOrchestrator::new(
        bank_entry_service.clone(),
        link_repo.clone(),
        fund_payment_service.clone(),
        procedure_service.clone(),
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    );

    let patient = patient_service
        .create_patient(Some("Jeanne EXEMPLE".to_string()), None)
        .await
        .expect("seed patient");
    let fund = fund_service
        .create_fund("93".to_string(), "CPAM n° 93".to_string())
        .await
        .expect("seed fund");
    let procedure_type = procedure_type_service
        .add_procedure_type("Consultation".to_string(), BILLED, None)
        .await
        .expect("seed procedure type");
    let account = bank_account_service
        .create_account("Compte courant".to_string(), None)
        .await
        .expect("seed bank account");
    let source = procedure_service
        .create_procedure(
            patient.id.clone(),
            Some(fund.id.clone()),
            procedure_type.id.clone(),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            BILLED,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .expect("seed source procedure");
    // The fund paid it (FPM Stage 2): no public service writes this transition.
    sqlx::query(r#"UPDATE "procedure" SET payment_status = ? WHERE id = ?"#)
        .bind(status)
        .bind(&source.id)
        .execute(&pool)
        .await
        .expect("mark FUND_PAYED");

    Ctx {
        patient_service,
        orchestrator,
        procedure_orchestration,
        payments,
        wires,
        procedure_service,
        procedure_type_service,
        fund_payment_service,
        bank_entry_service,
        link_repo,
        refund_repo,
        source_id: source.id,
        patient_id: patient.id,
        fund_id: fund.id,
        proc_type_id: procedure_type.id,
        account_id: account.id,
        bus,
        pool,
    }
}

/// The bank entry of a refund that is not a linked one (REF-110).
fn entry_of(record: &ProcedureRefund) -> &str {
    let entry = record.refund_bank_transfer_id.as_deref();
    entry.expect("a bank entry")
}

fn refund_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
}

async fn create(ctx: &Ctx) {
    create_paid_by(ctx, "OutgoingWire").await;
}

async fn create_paid_by(ctx: &Ctx, transfer_type: &str) {
    ctx.orchestrator
        .create_overpayment(CreateOverpaymentRequest {
            source_procedure_id: ctx.source_id.clone(),
            refund_date: "2026-02-01".to_string(),
            transfer_type: transfer_type.to_string(),
            bank_account_id: ctx.account_id.clone(),
            reason: Some("Indu".to_string()),
        })
        .await
        .expect("the overpayment is created");
}

/// REF-090 to REF-160: every record the creation cascade writes, read back.
#[tokio::test]
async fn ref_090_to_160_creation_writes_each_step() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    create(&ctx).await;

    // REF-130 — the refund record links everything.
    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("REF-130: a refund record");
    assert_eq!(record.refund_date, refund_date());
    assert_eq!(record.reason.as_deref(), Some("Indu"));
    assert_eq!(record.previous_payment_status, ProcedureStatus::FundPaid);

    // REF-090 — the refund procedure mirrors the source, negative.
    let refund = ctx
        .procedure_service
        .read_procedure(&record.refund_procedure_id)
        .await?
        .expect("REF-090: the refund procedure");
    assert_eq!(refund.patient_id, ctx.patient_id);
    assert_eq!(refund.fund_id.as_deref(), Some(ctx.fund_id.as_str()));
    assert_eq!(refund.procedure_type_id, ctx.proc_type_id);
    assert_eq!(refund.billed_amount, -BILLED);
    assert_eq!(refund.payment_status, ProcedureStatus::OverpaymentRefund);
    assert_eq!(refund.procedure_date, refund_date());
    assert_eq!(refund.payment_method, PaymentMethod::BankTransfer);
    assert_eq!(refund.confirmed_payment_date, Some(refund_date()));
    assert_eq!(refund.paid_amount, Some(-BILLED));

    // REF-100 — the refund group, settled, holding the refund procedure only.
    let group = ctx
        .fund_payment_service
        .read_group(&record.refund_fund_payment_group_id)
        .await?
        .expect("REF-100: the refund group");
    assert_eq!(group.fund_id, ctx.fund_id);
    assert_eq!(group.total_amount, -BILLED);
    assert_eq!(group.payment_date, refund_date());
    assert_eq!(group.status, FundPaymentGroupStatus::BankPaid);
    assert!(group.is_locked);
    assert_eq!(group.origin, GroupOrigin::Refund);
    let lines: Vec<&str> = group
        .lines
        .iter()
        .map(|l| l.procedure_id.as_str())
        .collect();
    assert_eq!(lines, vec![record.refund_procedure_id.as_str()]);

    // REF-110 — the outgoing transfer.
    let transfer = ctx
        .bank_entry_service
        .read_transfer(entry_of(&record))
        .await?
        .expect("REF-110: the refund transfer");
    assert_eq!(transfer.amount, -BILLED);
    assert_eq!(transfer.transfer_date, refund_date());
    assert_eq!(transfer.transfer_type, BankEntryType::FundOutgoingWire);
    assert_eq!(transfer.bank_account.id, ctx.account_id);

    // REF-120 — the transfer is linked to the group.
    let linked = ctx.link_repo.get_fund_group_ids(&transfer.id).await?;
    assert_eq!(linked, vec![group.id.clone()]);

    // REF-160 — the source is Overpaid.
    let source = ctx
        .procedure_service
        .read_procedure(&ctx.source_id)
        .await?
        .expect("the source procedure");
    assert_eq!(source.payment_status, ProcedureStatus::Overpaid);
    Ok(())
}

/// REF-210: the cancellation removes every record the creation wrote and
/// gives the source back its previous status.
#[tokio::test]
async fn ref_210_cancellation_removes_each_step() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    create(&ctx).await;
    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("a refund record");

    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;

    let source = ctx
        .procedure_service
        .read_procedure(&ctx.source_id)
        .await?
        .expect("the source procedure");
    assert_eq!(source.payment_status, ProcedureStatus::FundPaid);
    assert!(ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .is_none());
    assert!(ctx
        .link_repo
        .get_fund_group_ids(entry_of(&record))
        .await?
        .is_empty());
    assert!(ctx
        .bank_entry_service
        .read_transfer(entry_of(&record))
        .await?
        .is_none());
    assert!(ctx
        .fund_payment_service
        .read_group(&record.refund_fund_payment_group_id)
        .await?
        .is_none());
    assert!(ctx
        .procedure_service
        .read_procedure(&record.refund_procedure_id)
        .await?
        .is_none());
    Ok(())
}

/// REF-170: changing an Overpaid source's type changes its refund procedure's
/// type too, whatever status the edit gives: the recorded one decides.
#[tokio::test]
async fn ref_170_a_new_source_type_reaches_the_refund_procedure() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    create(&ctx).await;
    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("a refund record");
    let new_type = ctx
        .procedure_type_service
        .add_procedure_type("Bilan".to_string(), BILLED, None)
        .await?;
    let source = ctx
        .procedure_service
        .read_procedure(&ctx.source_id)
        .await?
        .expect("the source procedure");
    let retyped = Procedure::restore(
        source.id,
        source.patient_id,
        source.fund_id,
        new_type.id.clone(),
        source.procedure_date,
        source.billed_amount,
        source.payment_method,
        source.fund_reconciliation_date,
        source.confirmed_payment_date,
        source.paid_amount,
        ProcedureStatus::DirectlyPaid,
    );

    ctx.procedure_orchestration.edit_procedure(retyped).await?;

    let refund = ctx
        .procedure_service
        .read_procedure(&record.refund_procedure_id)
        .await?
        .expect("the refund procedure");
    assert_eq!(refund.procedure_type_id, new_type.id);
    let source = ctx
        .procedure_service
        .read_procedure(&ctx.source_id)
        .await?
        .expect("the source procedure");
    assert_eq!(source.procedure_type_id, new_type.id);
    Ok(())
}

/// PRO-190, REF-200 — the date of the source, linked to its payment, and any edit of its
/// refund are refused, and nothing is written.
#[tokio::test]
async fn pro_190_ref_200_a_refused_edit_writes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    create(&ctx).await;
    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("a refund record");
    let source = source_of(&ctx).await?;
    let mut redated = source.clone();
    redated.procedure_date -= chrono::Duration::days(1);
    let refund = ctx
        .procedure_service
        .read_procedure(&record.refund_procedure_id)
        .await?
        .expect("the refund procedure");
    let before = stored(&ctx).await?;

    let source_edit = ctx.procedure_orchestration.edit_procedure(redated).await;
    let refund_edit = ctx.procedure_orchestration.edit_procedure(refund).await;

    assert!(
        matches!(
            source_edit,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::ProcedureEditTypeOnly
            ))
        ),
        "{source_edit:?}"
    );
    assert!(
        matches!(
            refund_edit,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::RefundProcedureNotEditable
            ))
        ),
        "{refund_edit:?}"
    );
    assert_eq!(source_of(&ctx).await?, source);
    assert_eq!(stored(&ctx).await?, before);
    Ok(())
}

/// PRO-255 — an edit that changes nothing publishes nothing, one that is saved does.
#[tokio::test]
async fn pro_255_only_a_saved_edit_is_announced() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    create(&ctx).await;
    let new_type = ctx
        .procedure_type_service
        .add_procedure_type("Bilan".to_string(), BILLED, None)
        .await?;
    let source = source_of(&ctx).await?;
    let mut retyped = source.clone();
    retyped.procedure_type_id = new_type.id;
    let mut announced = ctx.bus.subscribe::<ProcedureUpdated>()?;

    ctx.procedure_orchestration.edit_procedure(source).await?;
    assert!(announced.try_recv().is_err(), "nothing changed");

    ctx.procedure_orchestration.edit_procedure(retyped).await?;
    assert!(announced.try_recv().is_ok(), "a saved edit");
    Ok(())
}

/// REF-060, REF-090, REF-110: each transfer type the user picks sets the
/// refund procedure's payment method and the transfer's type.
#[tokio::test]
async fn ref_090_110_each_transfer_type_maps_to_its_method() -> anyhow::Result<()> {
    for (picked, method, transfer_type) in [
        (
            "CreditCard",
            PaymentMethod::BankCard,
            BankEntryType::PatientCreditCard,
        ),
        ("Check", PaymentMethod::Check, BankEntryType::PatientCheck),
        (
            "OutgoingWire",
            PaymentMethod::BankTransfer,
            BankEntryType::FundOutgoingWire,
        ),
    ] {
        let ctx = build_ctx().await;
        create_paid_by(&ctx, picked).await;
        let record = ctx
            .refund_repo
            .find_by_source_procedure_id(&ctx.source_id)
            .await?
            .expect("a refund record");

        let refund = ctx
            .procedure_service
            .read_procedure(&record.refund_procedure_id)
            .await?
            .expect("the refund procedure");
        assert_eq!(refund.payment_method, method, "{picked}");
        let transfer = ctx
            .bank_entry_service
            .read_transfer(entry_of(&record))
            .await?
            .expect("the refund transfer");
        assert_eq!(transfer.transfer_type, transfer_type, "{picked}");
    }
    Ok(())
}

/// REF-130, REF-210: a partially paid source is stored as such and gets that
/// status back when the refund is cancelled.
#[tokio::test]
async fn ref_130_210_a_partially_paid_source_gets_its_status_back() -> anyhow::Result<()> {
    let ctx = build_ctx_paid_as("PARTIALLY_FUND_PAYED").await;
    create(&ctx).await;
    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("a refund record");
    assert_eq!(
        record.previous_payment_status,
        ProcedureStatus::PartiallyFundPaid
    );

    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;

    let source = ctx
        .procedure_service
        .read_procedure(&ctx.source_id)
        .await?
        .expect("the source procedure");
    assert_eq!(source.payment_status, ProcedureStatus::PartiallyFundPaid);
    Ok(())
}

// ---------------------------------------------------------------------------
// REF-045, REF-046 — every refusal at once, a check that writes nothing
// ---------------------------------------------------------------------------

fn request(ctx: &Ctx, date: &str, transfer_type: &str, account: &str) -> CreateOverpaymentRequest {
    CreateOverpaymentRequest {
        source_procedure_id: ctx.source_id.clone(),
        refund_date: date.to_string(),
        transfer_type: transfer_type.to_string(),
        bank_account_id: account.to_string(),
        reason: None,
    }
}

fn reasons(result: Result<(), OverpaymentError>) -> Vec<OverpaymentInvalidReason> {
    match result {
        Err(OverpaymentError::Task(OverpaymentTask::OverpaymentInvalid { reasons })) => reasons,
        other => panic!("expected OverpaymentInvalid, got {other:?}"),
    }
}

/// Nothing written: the source keeps its status and has no refund record.
async fn assert_nothing_written(ctx: &Ctx) -> anyhow::Result<()> {
    let source = ctx
        .procedure_service
        .read_procedure(&ctx.source_id)
        .await?
        .expect("the source");
    assert_eq!(source.payment_status, ProcedureStatus::FundPaid);
    assert!(ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .is_none());
    Ok(())
}

/// REF-045a — A refund with nothing filled is refused for the date, the
/// payment method and the account at once; nothing is written.
#[tokio::test]
async fn ref_045a_an_empty_refund_is_refused_for_every_field_at_once() -> anyhow::Result<()> {
    let ctx = build_ctx().await;

    let refused = reasons(
        ctx.orchestrator
            .create_overpayment(request(&ctx, " ", "", ""))
            .await,
    );

    assert_eq!(
        refused,
        vec![
            OverpaymentInvalidReason::DateMissing,
            OverpaymentInvalidReason::TransferTypeMissing,
            OverpaymentInvalidReason::BankAccountMissing,
        ]
    );
    assert_nothing_written(&ctx).await
}

/// One refused field alone, the rest filled: its reason only, nothing written.
async fn refused_alone(
    edit: impl FnOnce(&mut CreateOverpaymentRequest),
    expected: OverpaymentInvalidReason,
) -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    sqlx::query(r#"UPDATE "procedure" SET confirmed_payment_date = ? WHERE id = ?"#)
        .bind("2026-01-20")
        .bind(&ctx.source_id)
        .execute(&ctx.pool)
        .await?;
    let mut req = request(&ctx, "2026-02-01", "Check", &ctx.account_id);
    edit(&mut req);
    assert_eq!(
        reasons(ctx.orchestrator.create_overpayment(req).await),
        vec![expected]
    );
    assert_nothing_written(&ctx).await
}

/// REF-045b — No payment method.
#[tokio::test]
async fn ref_045b_no_payment_method_is_refused() -> anyhow::Result<()> {
    refused_alone(
        |r| r.transfer_type.clear(),
        OverpaymentInvalidReason::TransferTypeMissing,
    )
    .await
}

/// REF-045c — A blank refund date.
#[tokio::test]
async fn ref_045c_a_blank_date_is_refused() -> anyhow::Result<()> {
    refused_alone(
        |r| r.refund_date = " ".into(),
        OverpaymentInvalidReason::DateMissing,
    )
    .await
}

/// REF-045d — A refund dated in the future.
#[tokio::test]
async fn ref_045d_a_future_date_is_refused() -> anyhow::Result<()> {
    refused_alone(
        |r| r.refund_date = "2999-01-01".into(),
        OverpaymentInvalidReason::DateInFuture,
    )
    .await
}

/// REF-045e — A refund dated before the source's payment.
#[tokio::test]
async fn ref_045e_a_date_before_the_payment_is_refused() -> anyhow::Result<()> {
    refused_alone(
        |r| r.refund_date = "2026-01-10".into(),
        OverpaymentInvalidReason::DateBeforePayment,
    )
    .await
}

/// REF-045f — A day February does not have.
#[tokio::test]
async fn ref_045f_a_date_that_does_not_exist_is_refused() -> anyhow::Result<()> {
    refused_alone(
        |r| r.refund_date = "2026-02-31".into(),
        OverpaymentInvalidReason::DateInvalid,
    )
    .await
}

/// REF-045g — A reason of 256 characters.
#[tokio::test]
async fn ref_045g_a_reason_of_256_characters_is_refused() -> anyhow::Result<()> {
    refused_alone(
        |r| r.reason = Some("x".repeat(256)),
        OverpaymentInvalidReason::ReasonTooLong,
    )
    .await
}

/// REF-045 — A payment method REF-060 does not accept.
#[tokio::test]
async fn ref_045_a_rejected_payment_method_is_refused() -> anyhow::Result<()> {
    refused_alone(
        |r| r.transfer_type = "Cash".into(),
        OverpaymentInvalidReason::TransferTypeRejected,
    )
    .await
}

/// REF-045 — A date with blanks around it or a one-digit month and day is
/// recorded as read, on every record the cascade writes.
#[tokio::test]
async fn ref_045_a_date_is_recorded_as_read() -> anyhow::Result<()> {
    let ctx = build_ctx().await;

    ctx.orchestrator
        .create_overpayment(request(&ctx, " 2026-2-1 ", "Check", &ctx.account_id))
        .await?;

    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("a refund record");
    assert_eq!(record.refund_date, refund_date());
    let transfer = ctx
        .bank_entry_service
        .read_transfer(entry_of(&record))
        .await?
        .expect("the refund transfer");
    assert_eq!(transfer.transfer_date, refund_date());
    Ok(())
}

/// REF-046a, REF-046b — A check accepts a valid refund or names every refusal;
/// it writes nothing either way and does not judge an unknown account.
#[tokio::test]
async fn ref_046a_046b_a_check_writes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await;

    ctx.orchestrator
        .check_overpayment(request(&ctx, "2026-02-01", "Check", &ctx.account_id))
        .await?;
    ctx.orchestrator
        .check_overpayment(request(&ctx, "2026-02-01", "Check", "no-such-account"))
        .await?;
    let refused = reasons(
        ctx.orchestrator
            .check_overpayment(request(&ctx, "2026-02-01", "Check", ""))
            .await,
    );

    assert_eq!(refused, vec![OverpaymentInvalidReason::BankAccountMissing]);
    let unknown_source = CreateOverpaymentRequest {
        source_procedure_id: "no-such-procedure".to_string(),
        ..request(&ctx, "2026-02-01", "Check", &ctx.account_id)
    };
    assert!(matches!(
        ctx.orchestrator.check_overpayment(unknown_source).await,
        Err(OverpaymentError::Task(
            OverpaymentTask::SourceProcedureNotFound { .. }
        ))
    ));
    assert_nothing_written(&ctx).await
}

// ---------------------------------------------------------------------------
// REF-050, REF-210, REF-170 (#390) — one transaction: a failure writes nothing
// ---------------------------------------------------------------------------

/// Every row a refund touches, as text: equal before and after when nothing
/// was written.
async fn stored(ctx: &Ctx) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT 'procedure ' || id || ' ' || payment_status || ' ' || procedure_type_id FROM \"procedure\"
         UNION ALL SELECT 'group ' || id || ' ' || status FROM fund_payment_group
         UNION ALL SELECT 'line ' || id FROM fund_payment_line
         UNION ALL SELECT 'entry ' || id FROM bank_transfer
         UNION ALL SELECT 'link ' || id FROM bank_transfer_fund_group_link
         UNION ALL SELECT 'refund ' || id FROM procedure_refund
         ORDER BY 1",
    )
    .fetch_all(&ctx.pool)
    .await?)
}

/// Make every `operation` on `table` fail from now on.
async fn break_step(ctx: &Ctx, operation: &str, table: &str) -> anyhow::Result<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"CREATE TRIGGER broken BEFORE {operation} ON "{table}"
           BEGIN SELECT RAISE(ABORT, 'broken step'); END"#
    )))
    .execute(&ctx.pool)
    .await?;
    Ok(())
}

/// The three updates a refund publishes, received or not since the last call.
struct Events {
    procedures: tokio::sync::broadcast::Receiver<ProcedureUpdated>,
    groups: tokio::sync::broadcast::Receiver<FundPaymentGroupUpdated>,
    entries: tokio::sync::broadcast::Receiver<BankEntryUpdated>,
}

impl Events {
    fn of(ctx: &Ctx) -> anyhow::Result<Self> {
        Ok(Self {
            procedures: ctx.bus.subscribe::<ProcedureUpdated>()?,
            groups: ctx.bus.subscribe::<FundPaymentGroupUpdated>()?,
            entries: ctx.bus.subscribe::<BankEntryUpdated>()?,
        })
    }

    fn received(&mut self) -> [bool; 3] {
        [
            self.procedures.try_recv().is_ok(),
            self.groups.try_recv().is_ok(),
            self.entries.try_recv().is_ok(),
        ]
    }
}

/// REF-050 — Whichever step of the creation fails, nothing is written and
/// nothing is published.
#[tokio::test]
async fn ref_050_a_creation_that_fails_at_any_step_writes_nothing() -> anyhow::Result<()> {
    for (operation, table) in [
        ("INSERT", "procedure"),
        ("INSERT", "fund_payment_group"),
        ("INSERT", "fund_payment_line"),
        ("INSERT", "bank_transfer"),
        ("INSERT", "bank_transfer_fund_group_link"),
        ("INSERT", "procedure_refund"),
        ("UPDATE", "procedure"),
    ] {
        let ctx = build_ctx().await;
        let before = stored(&ctx).await?;
        break_step(&ctx, operation, table).await?;
        let mut events = Events::of(&ctx)?;

        let result = ctx
            .orchestrator
            .create_overpayment(request(&ctx, "2026-02-01", "Check", &ctx.account_id))
            .await;

        assert!(
            matches!(
                result,
                Err(OverpaymentError::Task(OverpaymentTask::DatabaseError))
            ),
            "{operation} {table}: {result:?}"
        );
        assert_eq!(stored(&ctx).await?, before, "{operation} {table}");
        assert_eq!(events.received(), [false; 3], "{operation} {table}");
    }
    Ok(())
}

/// REF-210 — Whichever step of the cancellation fails, the refund stays whole
/// and nothing is published.
#[tokio::test]
async fn ref_210_a_cancellation_that_fails_at_any_step_changes_nothing() -> anyhow::Result<()> {
    for (operation, table) in [
        ("UPDATE", "procedure"),
        ("DELETE", "procedure_refund"),
        ("DELETE", "bank_transfer_fund_group_link"),
        ("DELETE", "bank_transfer"),
        ("DELETE", "fund_payment_line"),
        ("DELETE", "fund_payment_group"),
        ("DELETE", "procedure"),
    ] {
        let ctx = build_ctx().await;
        create(&ctx).await;
        let before = stored(&ctx).await?;
        break_step(&ctx, operation, table).await?;
        let mut events = Events::of(&ctx)?;

        let result = ctx.orchestrator.cancel_overpayment(&ctx.source_id).await;

        assert!(
            matches!(
                result,
                Err(OverpaymentError::Task(OverpaymentTask::DatabaseError))
            ),
            "{operation} {table}: {result:?}"
        );
        assert_eq!(stored(&ctx).await?, before, "{operation} {table}");
        assert_eq!(events.received(), [false; 3], "{operation} {table}");
    }
    Ok(())
}

/// REF-210 (#588) — A refund procedure something still refers to is not
/// deleted: the whole cancellation is refused.
#[tokio::test]
async fn ref_210_a_refund_procedure_still_referred_to_refuses_the_cancellation(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    create(&ctx).await;
    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("a refund record");
    sqlx::query(
        "INSERT INTO bank_transfer (id, transfer_date, amount, transfer_type, bank_account_id)
         SELECT 'other-entry', transfer_date, amount, transfer_type, bank_account_id FROM bank_transfer",
    )
    .execute(&ctx.pool)
    .await?;
    sqlx::query(
        "INSERT INTO bank_transfer_procedure_link (id, bank_transfer_id, procedure_id)
         VALUES ('other-link', 'other-entry', ?)",
    )
    .bind(&record.refund_procedure_id)
    .execute(&ctx.pool)
    .await?;
    let before = stored(&ctx).await?;

    let result = ctx.orchestrator.cancel_overpayment(&ctx.source_id).await;

    assert!(
        matches!(
            result,
            Err(OverpaymentError::Task(OverpaymentTask::DatabaseError))
        ),
        "{result:?}"
    );
    assert_eq!(stored(&ctx).await?, before);
    Ok(())
}

/// REF-050, REF-210 — A refund recorded, then cancelled, tells the procedures,
/// the fund payments and the bank entries each time.
#[tokio::test]
async fn ref_050_210_a_refund_and_its_cancellation_publish_every_update() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let mut events = Events::of(&ctx)?;

    create(&ctx).await;
    assert_eq!(events.received(), [true; 3], "recorded");

    let mut events = Events::of(&ctx)?;
    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;
    assert_eq!(events.received(), [true; 3], "cancelled");
    Ok(())
}

/// REF-011 — A source with no fund is refused before anything is written.
#[tokio::test]
async fn ref_011_a_source_with_no_fund_writes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    sqlx::query(r#"UPDATE "procedure" SET fund_id = NULL WHERE id = ?"#)
        .bind(&ctx.source_id)
        .execute(&ctx.pool)
        .await?;
    let before = stored(&ctx).await?;

    let result = ctx
        .orchestrator
        .create_overpayment(request(&ctx, "2026-02-01", "Check", &ctx.account_id))
        .await;

    assert!(
        matches!(
            result,
            Err(OverpaymentError::Task(
                OverpaymentTask::SourceHasNoFund { .. }
            ))
        ),
        "{result:?}"
    );
    assert_eq!(stored(&ctx).await?, before);
    Ok(())
}

/// REF-070 — A refund never leaves from a technical account.
#[tokio::test]
async fn ref_070_a_technical_account_is_refused_as_unknown() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let before = stored(&ctx).await?;

    let result = ctx
        .orchestrator
        .create_overpayment(request(&ctx, "2026-02-01", "Check", CHECK_ACCOUNT_ID))
        .await;

    assert!(
        matches!(
            result,
            Err(OverpaymentError::Task(
                OverpaymentTask::BankAccountNotFound { .. }
            ))
        ),
        "{result:?}"
    );
    assert_eq!(stored(&ctx).await?, before);
    Ok(())
}

/// REF-170 — When the refund procedure cannot take the new type, the source
/// keeps its own too.
#[tokio::test]
async fn ref_170_a_type_that_does_not_reach_the_refund_changes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    create(&ctx).await;
    let new_type = ctx
        .procedure_type_service
        .add_procedure_type("Bilan".to_string(), BILLED, None)
        .await?;
    let mut source = ctx
        .procedure_service
        .read_procedure(&ctx.source_id)
        .await?
        .expect("the source procedure");
    source.procedure_type_id = new_type.id;
    let before = stored(&ctx).await?;
    sqlx::query(
        r#"CREATE TRIGGER broken BEFORE UPDATE ON "procedure"
           WHEN OLD.payment_status = 'OVERPAYMENT_REFUND'
           BEGIN SELECT RAISE(ABORT, 'broken step'); END"#,
    )
    .execute(&ctx.pool)
    .await?;

    let result = ctx.procedure_orchestration.edit_procedure(source).await;

    assert!(result.is_err(), "{result:?}");
    assert_eq!(stored(&ctx).await?, before);
    Ok(())
}

// ---------------------------------------------------------------------------
// REF-S6 to REF-S9 (#896) — the refund follows what the fund really paid
// ---------------------------------------------------------------------------

/// The source in an announced payment settled by a wire: the ids of both.
async fn paid_by_a_wire(ctx: &Ctx) -> anyhow::Result<(String, String)> {
    sqlx::query(r#"UPDATE "procedure" SET payment_status = 'CREATED' WHERE id = ?"#)
        .bind(&ctx.source_id)
        .execute(&ctx.pool)
        .await?;
    let group = ctx
        .payments
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-18".to_string(),
            vec![ctx.source_id.clone()],
        )
        .await?;
    let wire = ctx
        .wires
        .create_fund_transfer(
            ctx.account_id.clone(),
            "2026-01-20".to_string(),
            vec![group.id.clone()],
        )
        .await?;
    Ok((group.id, wire.transfer_id))
}

/// The source as an import stored it: 50,00 € billed, `received` paid by the fund.
async fn imported_with(ctx: &Ctx, received: Option<i64>) -> anyhow::Result<()> {
    sqlx::query(
        r#"UPDATE "procedure" SET payment_status = 'IMPORT_FUND_PAYED', billed_amount = 50000,
           paid_amount = ? WHERE id = ?"#,
    )
    .bind(received)
    .bind(&ctx.source_id)
    .execute(&ctx.pool)
    .await?;
    Ok(())
}

async fn source_of(ctx: &Ctx) -> anyhow::Result<Procedure> {
    let source = ctx.procedure_service.read_procedure(&ctx.source_id).await?;
    Ok(source.expect("the source procedure"))
}

/// REF-S6 — Once its wire is deleted, the payment of a refunded procedure is
/// neither deleted nor edited: the refund is cancelled first.
#[tokio::test]
async fn ref_s6_the_payment_of_a_refunded_procedure_is_kept() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group_id, wire_id) = paid_by_a_wire(&ctx).await?;
    create_paid_by(&ctx, "CreditCard").await;
    ctx.wires.delete_fund_transfer(wire_id).await?;
    let before = stored(&ctx).await?;

    let deletion = ctx.payments.delete_group_with_cleanup(&group_id).await;
    let edit = ctx
        .payments
        .update_group(
            group_id,
            "2026-01-19".to_string(),
            vec![ctx.source_id.clone()],
        )
        .await
        .map(|_| ());

    for refused in [deletion, edit] {
        assert!(
            matches!(
                refused,
                Err(FundPaymentManualManagementError::Task(
                    FundPaymentManualManagementTask::GroupHoldsRefund
                ))
            ),
            "{refused:?}"
        );
    }
    assert_eq!(stored(&ctx).await?, before);
    Ok(())
}

/// REF-S7 — An imported procedure paid in part is refunded what was received.
#[tokio::test]
async fn ref_s7_a_refund_takes_back_the_amount_received() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    imported_with(&ctx, Some(30_000)).await?;
    let shown = ctx.orchestrator.get_refund_source(&ctx.source_id).await?;
    assert_eq!(shown.refund_amount, 30_000);

    create_paid_by(&ctx, "CreditCard").await;

    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("a refund record");
    let refund = ctx
        .procedure_service
        .read_procedure(&record.refund_procedure_id)
        .await?
        .expect("the refund procedure");
    let group = ctx
        .fund_payment_service
        .read_group(&record.refund_fund_payment_group_id)
        .await?
        .expect("the refund's payment");
    let entry = ctx
        .bank_entry_service
        .read_transfer(entry_of(&record))
        .await?
        .expect("the refund's bank entry");
    assert_eq!(
        source_of(&ctx).await?.payment_status,
        ProcedureStatus::Overpaid
    );
    assert_eq!(
        [
            refund.billed_amount,
            refund.paid_amount.unwrap_or(0),
            group.total_amount,
            entry.amount
        ],
        [-30_000; 4]
    );
    Ok(())
}

/// REF-010 — Nothing received, nothing to refund.
#[tokio::test]
async fn ref_010_a_source_with_nothing_received_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    imported_with(&ctx, Some(0)).await?;
    let before = stored(&ctx).await?;

    let result = ctx
        .orchestrator
        .create_overpayment(request(&ctx, "2026-02-01", "Check", &ctx.account_id))
        .await;

    assert!(
        matches!(
            result,
            Err(OverpaymentError::Task(OverpaymentTask::SourceNotRefundable))
        ),
        "{result:?}"
    );
    assert_eq!(stored(&ctx).await?, before);
    Ok(())
}

/// REF-S8 — A refund cancelled once the wire is deleted leaves the procedure
/// reconciled, not paid.
#[tokio::test]
async fn ref_s8_a_source_whose_wire_is_gone_is_no_longer_paid() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (_, wire_id) = paid_by_a_wire(&ctx).await?;
    create_paid_by(&ctx, "CreditCard").await;
    ctx.wires.delete_fund_transfer(wire_id).await?;

    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;

    let source = source_of(&ctx).await?;
    assert_eq!(source.payment_status, ProcedureStatus::Reconciled);
    assert_eq!(source.payment_method, PaymentMethod::None);
    assert_eq!(source.confirmed_payment_date, None);
    assert_eq!(source.paid_amount, Some(BILLED));
    Ok(())
}

/// REF-259 — A wire whose date was edited since gives the source that date; one
/// left alone gives it back as it was.
#[tokio::test]
async fn ref_259_the_source_takes_the_date_its_wire_has_now() -> anyhow::Result<()> {
    for edited_to in [None, NaiveDate::from_ymd_opt(2026, 1, 25)] {
        let ctx = build_ctx().await;
        let (group_id, wire_id) = paid_by_a_wire(&ctx).await?;
        let paid = source_of(&ctx).await?;
        create_paid_by(&ctx, "CreditCard").await;
        if let Some(date) = edited_to {
            ctx.wires
                .update_fund_transfer(wire_id, date.to_string(), vec![group_id])
                .await?;
        }

        ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;

        let expected = match edited_to {
            None => paid,
            date => {
                let mut moved = paid;
                moved.confirmed_payment_date = date;
                moved
            }
        };
        assert_eq!(source_of(&ctx).await?, expected);
    }
    Ok(())
}

/// REF-259 — Paid in part, then its wire deleted: reconciled in part, the amount
/// received kept.
#[tokio::test]
async fn ref_259_a_source_paid_in_part_is_reconciled_in_part() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (_, wire_id) = paid_by_a_wire(&ctx).await?;
    sqlx::query(
        r#"UPDATE "procedure" SET payment_status = 'PARTIALLY_FUND_PAYED', paid_amount = 30000
           WHERE id = ?"#,
    )
    .bind(&ctx.source_id)
    .execute(&ctx.pool)
    .await?;
    create_paid_by(&ctx, "CreditCard").await;
    ctx.wires.delete_fund_transfer(wire_id).await?;

    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;

    let source = source_of(&ctx).await?;
    assert_eq!(source.payment_status, ProcedureStatus::PartiallyReconciled);
    assert_eq!(source.confirmed_payment_date, None);
    assert_eq!(source.paid_amount, Some(30_000));
    Ok(())
}

/// REF-259 — Its payment taken off the wire: no wire pays the source any more.
#[tokio::test]
async fn ref_259_a_source_whose_payment_left_the_wire_is_no_longer_paid() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (_, wire_id) = paid_by_a_wire(&ctx).await?;
    create_paid_by(&ctx, "CreditCard").await;
    let source = source_of(&ctx).await?;
    let other = ctx
        .procedure_service
        .create_procedure(
            source.patient_id,
            source.fund_id,
            source.procedure_type_id,
            source.procedure_date,
            BILLED,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await?;
    let other_group = ctx
        .payments
        .create_group(
            ctx.fund_id.clone(),
            "2026-01-18".to_string(),
            vec![other.id],
        )
        .await?;
    ctx.wires
        .update_fund_transfer(wire_id, "2026-01-20".to_string(), vec![other_group.id])
        .await?;

    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;

    let source = source_of(&ctx).await?;
    assert_eq!(source.payment_status, ProcedureStatus::Reconciled);
    assert_eq!(source.confirmed_payment_date, None);
    Ok(())
}

/// REF-259 — Its wire deleted, then recorded again: paid on the new wire's date.
#[tokio::test]
async fn ref_259_a_source_whose_wire_is_recorded_again_is_paid_by_it() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let (group_id, wire_id) = paid_by_a_wire(&ctx).await?;
    create_paid_by(&ctx, "CreditCard").await;
    ctx.wires.delete_fund_transfer(wire_id).await?;
    ctx.wires
        .create_fund_transfer(
            ctx.account_id.clone(),
            "2026-01-28".to_string(),
            vec![group_id],
        )
        .await?;

    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;

    let source = source_of(&ctx).await?;
    assert_eq!(source.payment_status, ProcedureStatus::FundPaid);
    assert_eq!(
        source.confirmed_payment_date,
        NaiveDate::from_ymd_opt(2026, 1, 28)
    );
    Ok(())
}

/// REF-S9 — The refund of an imported procedure is cancelled: it is imported
/// again, its received amount kept.
#[tokio::test]
async fn ref_s9_an_imported_source_is_imported_again() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    imported_with(&ctx, Some(30_000)).await?;
    let imported = source_of(&ctx).await?;
    create_paid_by(&ctx, "CreditCard").await;

    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;

    assert_eq!(source_of(&ctx).await?, imported);
    assert_eq!(imported.payment_status, ProcedureStatus::ImportFundPaid);
    Ok(())
}

/// REF-020 — An unknown source has no amount to show.
#[tokio::test]
async fn ref_020_an_unknown_source_is_refused() {
    let ctx = build_ctx().await;

    let result = ctx.orchestrator.get_refund_source("unknown").await;

    assert!(
        matches!(
            result,
            Err(OverpaymentError::Task(
                OverpaymentTask::SourceProcedureNotFound { .. }
            ))
        ),
        "{result:?}"
    );
}

/// REF-S10, REF-S11 — A written-off import is refunded what was received: it
/// keeps its write-off and its date, and so it does once the refund is cancelled,
/// out of the unpaid list (REF-261).
#[tokio::test]
async fn ref_s10_s11_261_a_refund_and_its_cancellation_keep_the_write_off() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    imported_with(&ctx, Some(30_000)).await?;
    let written_off_on = NaiveDate::from_ymd_opt(2026, 1, 20).unwrap();
    ctx.procedure_service
        .write_off_procedure(&ctx.source_id, written_off_on)
        .await?;

    create_paid_by(&ctx, "CreditCard").await;
    let refunded = source_of(&ctx).await?;
    assert_eq!(refunded.payment_status, ProcedureStatus::Overpaid);
    assert_eq!(refunded.written_off_on(), Some(written_off_on), "REF-S10");
    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&ctx.source_id)
        .await?
        .expect("a refund record");
    let refund = ctx
        .procedure_service
        .read_procedure(&record.refund_procedure_id)
        .await?
        .expect("REF-S10: the refund is a procedure of its own");
    assert_eq!(refund.billed_amount, -30_000);
    assert_eq!(refund.written_off_on(), None);

    // REF-261: an edit of its type, the only one it accepts (PRO-190), keeps the write-off too.
    let new_type = ctx
        .procedure_type_service
        .add_procedure_type("Bilan".to_string(), BILLED, None)
        .await?;
    let mut retyped = refunded.clone();
    retyped.procedure_type_id = new_type.id;
    ctx.procedure_orchestration.edit_procedure(retyped).await?;
    assert_eq!(
        source_of(&ctx).await?.written_off_on(),
        Some(written_off_on)
    );

    ctx.orchestrator.cancel_overpayment(&ctx.source_id).await?;
    let cancelled = source_of(&ctx).await?;
    assert_eq!(cancelled.payment_status, ProcedureStatus::ImportFundPaid);
    assert_eq!(cancelled.written_off_on(), Some(written_off_on), "REF-S11");
    let unpaid = ctx
        .procedure_service
        .read_unpaid_procedures("2026-01", "2026-01")
        .await?;
    assert!(unpaid.iter().all(|u| u.procedure.id != ctx.source_id));
    Ok(())
}

/// The scenario's dates are a year back: a refund is never in the future (REF-045).
#[tokio::test]
async fn pro_s9_the_last_procedure_left_is_a_refund() -> anyhow::Result<()> {
    let ctx = build_ctx().await;
    let emma = (ctx.patient_service)
        .create_patient(Some("Emma Exemple".to_string()), None)
        .await?;
    let on = |day: u32| NaiveDate::from_ymd_opt(2025, 9, day).expect("a valid date");
    let typed = |day: u32, billed_amount: i64, paid: bool| CreateProcedureRequest {
        patient_id: emma.id.clone(),
        fund_id: Some(ctx.fund_id.clone()),
        procedure_type_id: ctx.proc_type_id.clone(),
        procedure_date: on(day),
        billed_amount,
        payment_method: None,
        confirmed_payment_date: paid.then(|| on(day)),
        paid_amount: paid.then_some(billed_amount),
        expected_payment_method: Default::default(),
        is_confirmed: false,
    };
    let form = &ctx.procedure_orchestration;
    let paid = form.create_procedure(typed(5, 30_000, true)).await?;
    let source = paid.id;
    let refund = CreateOverpaymentRequest {
        source_procedure_id: source.clone(),
        ..request(&ctx, "2025-09-20", "CreditCard", &ctx.account_id)
    };
    ctx.orchestrator.create_overpayment(refund).await?;

    let mistaken = form.create_procedure(typed(25, 50_000, false)).await?;
    form.delete_procedure(&mistaken.id).await?;

    let amount = || async {
        let emma = ctx.patient_service.read_patient(&emma.id).await?;
        anyhow::Ok(emma.and_then(|emma| emma.latest_procedure_amount))
    };
    assert_eq!(amount().await?, Some(30_000));
    // PRO-261 — nor does the refund's cancellation move it.
    ctx.orchestrator.cancel_overpayment(&source).await?;
    assert_eq!(amount().await?, Some(30_000));
    Ok(())
}
