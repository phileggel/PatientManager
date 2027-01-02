//! How a procedure is to be paid (`docs/spec/core/procedure-orchestration.md`, PRO-221 to
//! PRO-254, PRO-334, PRO-335), from the form and from the workbook, on an in-memory SQLite
//! database.

#[path = "common/bank.rs"]
mod bank;
use bank::{bank_entries, bank_links};

#[path = "common/excel_import.rs"]
mod excel_import;

use std::sync::Arc;

use chrono::NaiveDate;
use excel_import::{build_ctx, import_sheets, Ctx};
use patient_manager_app::{
    context::{
        bank::{
            BankEntryService, BankEntryType, SqliteBankAccountRepository,
            SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
        },
        fund::{FundPaymentService, SqliteFundPaymentRepository, SqliteFundRepository},
        procedure::{
            ExpectedPaymentMethod, ListedProcedure, Procedure, ProcedureError, ProcedureService,
            ProcedureStatus, ReadPayment, ReadPaymentMethod, SqliteProcedureRefundRepository,
            SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::{
        bank_manual_match::BankManualMatchOrchestrator,
        excel_import::ParseExcelResponse,
        procedure_orchestration::{
            CreateProcedureRequest, ProcedureOrchestrationError, ProcedureOrchestrationService,
        },
    },
};

const PATIENT: &str = "patient-1";
const PARIS: &str = "fund-paris";
const LYON: &str = "fund-lyon";

struct Desk {
    form: ProcedureOrchestrationService,
    payments: BankManualMatchOrchestrator,
    db: Ctx,
}

/// The procedures' form and the direct payments, one patient and two funds recorded.
async fn open() -> anyhow::Result<Desk> {
    let db = build_ctx().await?;
    sqlx::raw_sql(
        "INSERT INTO patient (id, is_anonymous) VALUES ('patient-1', 0);
         INSERT INTO fund (id, fund_identifier, name)
         VALUES ('fund-paris', '750', 'CPAM Paris'), ('fund-lyon', '690', 'CPAM Lyon');",
    )
    .execute(&db.pool)
    .await?;
    let bus = Arc::new(EventBus::new());
    let procedures = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(db.pool.clone())),
        bus.clone(),
    ));
    let transactions = Arc::new(SqlxTransactionManager::new(db.pool.clone()));
    let form = ProcedureOrchestrationService {
        context_procedure_service: procedures.clone(),
        patient_repository: Arc::new(
            patient_manager_app::context::patient::SqlitePatientRepository::new(db.pool.clone()),
        ),
        procedure_type_repository: Arc::new(SqliteProcedureTypeRepository::new(db.pool.clone())),
        fund_repository: Arc::new(SqliteFundRepository::new(db.pool.clone())),
        procedure_refund_repository: Arc::new(SqliteProcedureRefundRepository::new(
            db.pool.clone(),
        )),
        patient_service: db.patients.clone(),
        bank_entries: bank_entries(&db.pool, &bus),
        bank_links: bank_links(&db.pool),
        tracking: transactions.clone(),
    };
    let payments = BankManualMatchOrchestrator::new(
        Arc::new(BankEntryService::new(
            Arc::new(SqliteBankEntryRepository::new(db.pool.clone())),
            Arc::new(SqliteBankAccountRepository::new(db.pool.clone())),
            bus.clone(),
        )),
        Arc::new(SqliteBankEntryLinkRepository::new(db.pool.clone())),
        Arc::new(FundPaymentService::new(
            Arc::new(SqliteFundPaymentRepository::new(db.pool.clone())),
            bus,
        )),
        procedures,
        transactions,
    );
    Ok(Desk { form, payments, db })
}

impl Desk {
    async fn add(&self, expected: ExpectedPaymentMethod) -> anyhow::Result<Procedure> {
        let request = CreateProcedureRequest {
            patient_id: PATIENT.to_string(),
            fund_id: Some(PARIS.to_string()),
            procedure_type_id: self.db.visit.clone(),
            procedure_date: day(10),
            billed_amount: 50_000,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            expected_payment_method: expected,
            is_confirmed: true,
        };
        Ok(self.form.create_procedure(request).await?)
    }

    /// Takes the database back to the version without the expected payment, then upgrades it.
    async fn upgrade_from_the_version_before(&self) -> anyhow::Result<()> {
        sqlx::raw_sql(r#"ALTER TABLE "procedure" DROP COLUMN expected_payment_method"#)
            .execute(&self.db.pool)
            .await?;
        sqlx::raw_sql(include_str!(
            "../migrations/20270101_procedure_expected_payment_method.sql"
        ))
        .execute(&self.db.pool)
        .await?;
        Ok(())
    }

    async fn pay_by_cheque(&self, id: &str) -> anyhow::Result<()> {
        self.payments
            .create_direct_transfer(
                String::new(),
                "2026-12-15".to_string(),
                BankEntryType::PatientCheck,
                vec![id.to_string()],
            )
            .await?;
        Ok(())
    }

    async fn delete_the_cheque(&self) -> anyhow::Result<()> {
        let cheque: String =
            sqlx::query_scalar("SELECT bank_transfer_id FROM bank_transfer_procedure_link")
                .fetch_one(&self.db.pool)
                .await?;
        self.payments.delete_direct_transfer(cheque).await?;
        Ok(())
    }

    async fn listed(&self, id: &str) -> anyhow::Result<ListedProcedure> {
        let listed = self.form.list_procedures().await?;
        Ok((listed.into_iter().find(|l| l.procedure.id == id)).expect("a listed procedure"))
    }
}

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).expect("a real date")
}

fn to_be_paid(method: ReadPaymentMethod) -> ReadPayment {
    ReadPayment { method, date: None }
}

#[tokio::test]
async fn pro_s19_a_procedure_recorded_for_a_fund_becomes_one_to_be_paid_by_card(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let recorded = desk.add(ExpectedPaymentMethod::Fund).await?;
    desk.upgrade_from_the_version_before().await?;
    let before = desk.listed(&recorded.id).await?;
    assert_eq!(before.payment, to_be_paid(ReadPaymentMethod::Fund));
    assert!(before.actions.can_change_expected_payment_method);

    let sent = recorded.clone().expecting(ExpectedPaymentMethod::BankCard);
    desk.form.edit_procedure(sent).await?;

    let after = desk.listed(&recorded.id).await?;
    assert_eq!(after.payment, to_be_paid(ReadPaymentMethod::BankCard));
    assert_eq!(after.procedure.fund_id.as_deref(), Some(PARIS));
    Ok(())
}

#[tokio::test]
async fn pro_s22_a_late_procedure_becomes_one_to_be_paid_by_cheque() -> anyhow::Result<()> {
    let desk = open().await?;
    let late = desk.add(ExpectedPaymentMethod::Fund).await?;
    let paid = desk.add(ExpectedPaymentMethod::Fund).await?;
    sqlx::query(
        r#"UPDATE "procedure" SET payment_status = 'RECONCILIATED', procedure_date = '2026-12-20'
           WHERE id = ?"#,
    )
    .bind(&paid.id)
    .execute(&desk.db.pool)
    .await?;
    assert!(desk.listed(&late.id).await?.is_overdue);

    let sent = late.clone().expecting(ExpectedPaymentMethod::Check);
    desk.form.edit_procedure(sent).await?;

    let after = desk.listed(&late.id).await?;
    assert!(!after.is_overdue);
    assert_eq!(after.payment, to_be_paid(ReadPaymentMethod::Check));
    Ok(())
}

#[tokio::test]
async fn pro_s20_a_cheque_recorded_by_mistake_then_deleted_gives_back_the_card(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let id = desk.add(ExpectedPaymentMethod::BankCard).await?.id;

    desk.pay_by_cheque(&id).await?;
    let paid = desk.listed(&id).await?;
    let by_cheque = ReadPayment {
        method: ReadPaymentMethod::Check,
        date: Some(day(15)),
    };
    assert_eq!(paid.payment, by_cheque);
    assert!(!paid.actions.can_change_expected_payment_method);

    desk.delete_the_cheque().await?;

    let reverted = desk.listed(&id).await?;
    assert_eq!(reverted.procedure.payment_status, ProcedureStatus::Created);
    assert_eq!(reverted.payment, to_be_paid(ReadPaymentMethod::BankCard));
    Ok(())
}

#[tokio::test]
async fn pro_s23_a_cheque_older_than_the_upgrade_then_deleted_leaves_one_expected(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let id = desk.add(ExpectedPaymentMethod::Fund).await?.id;
    desk.pay_by_cheque(&id).await?;
    desk.upgrade_from_the_version_before().await?;

    desk.delete_the_cheque().await?;

    let reverted = desk.listed(&id).await?;
    assert_eq!(reverted.procedure.payment_status, ProcedureStatus::Created);
    assert_eq!(reverted.payment, to_be_paid(ReadPaymentMethod::Check));
    Ok(())
}

#[tokio::test]
async fn pro_s21_the_workbooks_code_does_not_say_how_an_unpaid_procedure_is_to_be_paid(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let parsed: ParseExcelResponse = serde_json::from_value(serde_json::json!({
        "patients": [{
            "temp_id": "tmp-patient", "name": "Louis Exemple", "ssn": "1000000000001",
            "latest_fund": null,
        }],
        "patients_listed": true, "row_ssns": [], "sheets": ["Mai"], "total_records": 1,
        "parsing_issues": { "skipped_rows": [], "missing_sheets": [], "unread_sheets": [] },
        "funds": [],
        "procedures": [{
            "patient_name": "Louis Exemple", "patient_temp_id": "tmp-patient",
            "fund_temp_id": null, "procedure_type_tmp_id": "tmp-50000", "amount": 50000,
            "procedure_date": "2026-05-15", "sheet_month": "Mai", "payment_method": "CH",
            "confirmed_payment_date": null, "paid_amount": null, "awaited_amount": null,
            "source_row": 2,
        }],
    }))?;

    import_sheets(&desk.db, parsed, &["Mai"]).await?;

    let listed = desk.form.list_procedures().await?;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].procedure.payment_status, ProcedureStatus::Created);
    assert_eq!(listed[0].payment, to_be_paid(ReadPaymentMethod::Fund));
    Ok(())
}

#[tokio::test]
async fn pro_254_a_change_of_fund_leaves_it_alone() -> anyhow::Result<()> {
    let desk = open().await?;
    let mut sent = desk.add(ExpectedPaymentMethod::Check).await?;
    for fund in [Some(LYON.to_string()), None] {
        sent.fund_id = fund;
        desk.form.edit_procedure(sent.clone()).await?;
        let listed = desk.listed(&sent.id).await?;
        assert_eq!(listed.procedure.fund_id, sent.fund_id);
        assert_eq!(listed.payment, to_be_paid(ReadPaymentMethod::Check));
    }
    Ok(())
}

#[tokio::test]
async fn pro_256_its_refusal_comes_before_that_of_an_unknown_fund_and_nothing_is_saved(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let id = desk.add(ExpectedPaymentMethod::Fund).await?.id;
    sqlx::query(
        r#"UPDATE "procedure" SET payment_status = 'IMPORT_FUND_PAYED', paid_amount = 50000"#,
    )
    .execute(&desk.db.pool)
    .await?;
    let stored = desk.listed(&id).await?.procedure;
    let mut sent = stored.clone().expecting(ExpectedPaymentMethod::Check);
    sent.fund_id = Some("unknown".to_string());

    let refused = desk.form.edit_procedure(sent).await;

    assert!(
        matches!(
            refused,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::ExpectedPaymentMethodNotEditable
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(desk.listed(&id).await?.procedure, stored);
    Ok(())
}
