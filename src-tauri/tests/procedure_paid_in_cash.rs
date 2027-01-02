//! A procedure paid in cash and its own payment, written together
//! (`docs/spec/core/procedure-orchestration.md`, PRO-360 to PRO-368, PRO-S24 to PRO-S33), on an in-memory SQLite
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
        bank::{BankEntry, BankEntryService, BankEntryType, CASH_ACCOUNT_ID},
        fund::{FundPaymentService, SqliteFundPaymentRepository, SqliteFundRepository},
        patient::SqlitePatientRepository,
        procedure::{
            AwaitedFrom, ExpectedPaymentMethod, ListedProcedure, Procedure, ProcedureError,
            ProcedureService, ProcedureStatus, SqliteProcedureRefundRepository,
            SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{
        event_bus::{BankEntryUpdated, EventBus, ProcedureUpdated},
        uow::SqlxTransactionManager,
    },
    use_cases::{
        bank_manual_match::BankManualMatchOrchestrator,
        excel_import::{ParseExcelResponse, ProcedureHold, RefusedSheetReason},
        procedure_orchestration::{
            CreateProcedureRequest, ProcedureEdit, ProcedureOrchestrationError,
            ProcedureOrchestrationService,
        },
    },
};

struct Desk {
    form: ProcedureOrchestrationService,
    payments: BankManualMatchOrchestrator,
    entries: Arc<BankEntryService>,
    bus: Arc<EventBus>,
    db: Ctx,
}

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).expect("a real date")
}

async fn open() -> anyhow::Result<Desk> {
    let db = build_ctx().await?;
    let pool = db.pool.clone();
    sqlx::raw_sql(
        "INSERT INTO patient (id, is_anonymous) VALUES ('patient-1', 0);
         INSERT INTO fund (id, fund_identifier, name) VALUES ('fund-1', '750', 'CPAM Paris');
         INSERT INTO procedure_type (id, name, default_amount)
         VALUES ('type-1', 'Consultation', 45000), ('type-2', 'Bilan', 60000);",
    )
    .execute(&pool)
    .await?;
    let bus = Arc::new(EventBus::new());
    let procedures = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(pool.clone())),
        bus.clone(),
    ));
    let patients = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let entries = bank_entries(&pool, &bus);
    let transactions = Arc::new(SqlxTransactionManager::new(pool.clone()));
    let form = ProcedureOrchestrationService {
        context_procedure_service: procedures.clone(),
        patient_repository: patients,
        procedure_type_repository: Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
        fund_repository: Arc::new(SqliteFundRepository::new(pool.clone())),
        procedure_refund_repository: Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
        patient_service: db.patients.clone(),
        bank_entries: entries.clone(),
        bank_links: bank_links(&pool),
        tracking: transactions.clone(),
    };
    let payments = BankManualMatchOrchestrator::new(
        entries.clone(),
        bank_links(&pool),
        Arc::new(FundPaymentService::new(
            Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
            bus.clone(),
        )),
        procedures,
        transactions,
    );
    Ok(Desk {
        form,
        payments,
        entries,
        bus,
        db,
    })
}

impl Desk {
    /// A consultation of 14/12/2026 at 45,00 €, to be paid by `method`.
    async fn add(&self, method: ExpectedPaymentMethod) -> anyhow::Result<Procedure> {
        self.add_billed(method, 45_000).await
    }

    async fn add_billed(
        &self,
        method: ExpectedPaymentMethod,
        billed_amount: i64,
    ) -> anyhow::Result<Procedure> {
        let request = CreateProcedureRequest {
            patient_id: "patient-1".to_string(),
            fund_id: Some("fund-1".to_string()),
            procedure_type_id: "type-1".to_string(),
            procedure_date: day(14),
            billed_amount,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            expected_payment_method: method,
            is_confirmed: true,
        };
        Ok(self.form.create_procedure(request).await?)
    }

    async fn listed(&self, id: &str) -> anyhow::Result<ListedProcedure> {
        let listed = self.form.list_procedures().await?;
        let found = listed.into_iter().find(|line| line.procedure.id == id);
        found.ok_or_else(|| anyhow::anyhow!("no procedure {id}"))
    }

    /// The cash payments recorded: their day and their amount.
    async fn cash(&self) -> anyhow::Result<Vec<(NaiveDate, i64)>> {
        let entries: Vec<BankEntry> = self.entries.read_all_transfers().await?;
        assert!(entries
            .iter()
            .all(|entry| entry.bank_account.id == CASH_ACCOUNT_ID
                && entry.transfer_type == BankEntryType::PatientCash));
        let mut cash: Vec<_> = (entries.iter())
            .map(|entry| (entry.transfer_date, entry.amount))
            .collect();
        cash.sort_unstable();
        Ok(cash)
    }

    async fn pay_in_cash(&self, date: &str, procedures: &[&Procedure]) -> anyhow::Result<String> {
        let ids = procedures.iter().map(|p| p.id.clone()).collect();
        let cash = BankEntryType::PatientCash;
        let recorded = self
            .payments
            .create_direct_transfer(String::new(), date.to_string(), cash, ids)
            .await?;
        Ok(recorded.transfer_id)
    }
}

fn is_edit_refused(result: Result<ProcedureEdit, ProcedureOrchestrationError>) -> bool {
    matches!(
        result,
        Err(ProcedureOrchestrationError::Procedure(
            ProcedureError::ProcedureEditTypeOnly
        ))
    )
}

fn is_deletion_refused(result: Result<(), ProcedureOrchestrationError>) -> bool {
    matches!(
        result,
        Err(ProcedureOrchestrationError::Procedure(
            ProcedureError::ProcedureDeleteBlocked
        ))
    )
}

#[tokio::test]
async fn pro_220_pro_230_pro_360_a_procedure_added_in_cash_comes_with_its_payment(
) -> anyhow::Result<()> {
    let desk = open().await?;

    let added = desk.add(ExpectedPaymentMethod::Cash).await?;

    let line = desk.listed(&added.id).await?;
    assert_eq!(line.procedure.payment_status, ProcedureStatus::DirectlyPaid);
    assert!(line.is_paid_by_own_cash);
    assert_eq!(desk.cash().await?, [(day(14), 45_000)]);
    Ok(())
}

#[tokio::test]
async fn pro_360a_a_free_procedure_has_no_payment() -> anyhow::Result<()> {
    let desk = open().await?;

    let added = desk.add_billed(ExpectedPaymentMethod::Cash, 0).await?;

    assert_eq!(added.payment_status, ProcedureStatus::Created);
    assert_eq!(desk.cash().await?, []);
    Ok(())
}

#[tokio::test]
async fn pro_s25_pro_362_pro_362a_the_payment_follows_the_corrected_amount_and_date(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Cash).await?;
    let mut corrected = added.clone();
    corrected.billed_amount = 54_000;
    corrected.procedure_date = day(15);

    desk.form.edit_procedure(corrected).await?;

    assert_eq!(desk.cash().await?, [(day(15), 54_000)]);
    let line = desk.listed(&added.id).await?;
    assert_eq!(line.procedure.paid_amount, Some(54_000));
    assert!(line.is_paid_by_own_cash);
    Ok(())
}

#[tokio::test]
async fn pro_s28_pro_363a_a_payment_recorded_by_hand_another_day_keeps_its_date(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Fund).await?;
    desk.pay_in_cash("2026-12-20", &[&added]).await?;
    let mut moved = added.clone().expecting(ExpectedPaymentMethod::Cash);
    let unchanged = desk.form.edit_procedure(moved.clone()).await?;
    moved.procedure_date = day(11);

    desk.form.edit_procedure(moved).await?;

    assert_eq!(unchanged, ProcedureEdit::Unchanged);
    assert_eq!(desk.cash().await?, [(day(20), 45_000)]);
    let line = desk.listed(&added.id).await?;
    assert_eq!(line.procedure.procedure_date, day(11));
    assert_eq!(
        line.procedure.expected_payment_method(),
        ExpectedPaymentMethod::Cash
    );
    Ok(())
}

#[tokio::test]
async fn pro_s26_pro_364_another_method_removes_the_payment() -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Cash).await?;

    let by_check = added.clone().expecting(ExpectedPaymentMethod::Check);
    desk.form.edit_procedure(by_check).await?;

    let line = desk.listed(&added.id).await?;
    assert_eq!(line.procedure.payment_status, ProcedureStatus::Created);
    assert!(!line.is_paid_by_own_cash);
    assert_eq!(desk.cash().await?, []);
    Ok(())
}

#[tokio::test]
async fn pro_s27_pro_365_a_waiting_procedure_changed_to_cash_is_paid_on_its_own_date(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Fund).await?;

    let in_cash = added.clone().expecting(ExpectedPaymentMethod::Cash);
    desk.form.edit_procedure(in_cash).await?;

    assert!(desk.listed(&added.id).await?.is_paid_by_own_cash);
    assert_eq!(desk.cash().await?, [(day(14), 45_000)]);
    Ok(())
}

#[tokio::test]
async fn pro_s32_pro_365_a_deleted_payment_is_recorded_again_by_a_save_that_changes_nothing(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Cash).await?;
    let payment = desk.entries.read_all_transfers().await?.remove(0);
    desk.payments.delete_direct_transfer(payment.id).await?;
    let waiting = desk.listed(&added.id).await?.procedure;
    assert_eq!(waiting.payment_status, ProcedureStatus::Created);

    desk.form.edit_procedure(waiting).await?;

    assert!(desk.listed(&added.id).await?.is_paid_by_own_cash);
    assert_eq!(desk.cash().await?, [(day(14), 45_000)]);
    Ok(())
}

#[tokio::test]
async fn pro_s24_pro_030b_pro_366_a_deleted_procedure_takes_its_payment_with_it(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Cash).await?;

    desk.form.delete_procedure(&added.id).await?;

    assert!(desk.form.list_procedures().await?.is_empty());
    assert_eq!(desk.cash().await?, []);
    Ok(())
}

#[tokio::test]
async fn pro_s29_one_cash_payment_of_two_procedures_keeps_both_until_it_is_deleted(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let first = desk.add(ExpectedPaymentMethod::Fund).await?;
    let second = desk.add(ExpectedPaymentMethod::Fund).await?;
    let shared = desk.pay_in_cash("2026-12-20", &[&first, &second]).await?;
    let mut cheaper = first.clone();
    cheaper.billed_amount = 40_000;

    let edit = desk.form.edit_procedure(cheaper.clone()).await;
    let deletion = desk.form.delete_procedure(&first.id).await;

    assert!(is_edit_refused(edit));
    assert!(is_deletion_refused(deletion));
    assert!(!desk.listed(&first.id).await?.is_paid_by_own_cash);
    assert_eq!(desk.cash().await?, [(day(20), 90_000)]);

    desk.payments.delete_direct_transfer(shared).await?;
    desk.form
        .edit_procedure(cheaper.expecting(ExpectedPaymentMethod::Cash))
        .await?;

    assert!(desk.listed(&first.id).await?.is_paid_by_own_cash);
    assert_eq!(desk.cash().await?, [(day(14), 40_000)]);
    let second = desk.listed(&second.id).await?.procedure;
    assert_eq!(second.payment_status, ProcedureStatus::Created);
    Ok(())
}

#[tokio::test]
async fn pro_s30_a_procedure_made_free_loses_its_payment() -> anyhow::Result<()> {
    let desk = open().await?;
    let mut free = desk.add(ExpectedPaymentMethod::Cash).await?;
    free.billed_amount = 0;

    desk.form.edit_procedure(free.clone()).await?;

    let line = desk.listed(&free.id).await?;
    assert_eq!(line.procedure.payment_status, ProcedureStatus::Created);
    assert_eq!(line.procedure.billed_amount, 0);
    assert_eq!(desk.cash().await?, []);
    Ok(())
}

#[tokio::test]
async fn pro_s31_exi_160_its_month_is_not_imported_again() -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Cash).await?;
    let sheet: ParseExcelResponse = serde_json::from_value(serde_json::json!({
        "patients": [{
            "temp_id": "tmp-patient", "name": "Louis Exemple", "ssn": "1000000000001",
            "latest_fund": null,
        }],
        "patients_listed": true, "row_ssns": [], "sheets": ["Déc"], "total_records": 1,
        "parsing_issues": { "skipped_rows": [], "missing_sheets": [], "unread_sheets": [] },
        "funds": [],
        "procedures": [{
            "patient_name": "Louis Exemple", "patient_temp_id": "tmp-patient",
            "fund_temp_id": null, "procedure_type_tmp_id": "tmp-50000", "amount": 50000,
            "procedure_date": "2026-12-15", "sheet_month": "Déc", "payment_method": "CH",
            "confirmed_payment_date": null, "paid_amount": null, "awaited_amount": null,
            "source_row": 2,
        }],
    }))?;

    let result = import_sheets(&desk.db, sheet, &["Déc"]).await?;

    assert_eq!(
        result.refused_sheets[0].reason,
        RefusedSheetReason::MonthBlocked
    );
    let blocking = &result.blocked_months[0].procedures;
    assert_eq!(blocking.len(), 1);
    assert_eq!(blocking[0].procedure_id, added.id);
    let payment = ProcedureHold::BankEntry {
        date: day(14),
        amount: 45_000,
        entry_type: BankEntryType::PatientCash,
    };
    assert_eq!(blocking[0].holds, [payment]);
    let december = desk.form.list_procedures().await?;
    assert_eq!(december.len(), 1);
    assert_eq!(december[0].procedure, added);
    Ok(())
}

#[tokio::test]
async fn pro_s33_pro_365a_cash_for_the_rest_of_an_imported_procedure_records_no_payment(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let id = desk
        .add_billed(ExpectedPaymentMethod::Fund, 50_000)
        .await?
        .id;
    sqlx::query(
        r#"UPDATE "procedure" SET payment_status = 'IMPORT_FUND_PAYED', paid_amount = 30000"#,
    )
    .execute(&desk.db.pool)
    .await?;
    let imported = desk.listed(&id).await?.procedure;

    let in_cash = imported.expecting(ExpectedPaymentMethod::Cash);
    desk.form.edit_procedure(in_cash).await?;

    let line = desk.listed(&id).await?;
    assert_eq!(line.awaited_amount, 20_000);
    assert_eq!(line.awaited_from, AwaitedFrom::Patient);
    assert_eq!(desk.cash().await?, []);
    Ok(())
}

#[tokio::test]
async fn pro_190_pro_030a_a_cheque_of_its_own_keeps_a_procedure_as_it_is() -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Check).await?;
    let check = BankEntryType::PatientCheck;
    desk.payments
        .create_direct_transfer(
            String::new(),
            "2026-12-20".to_string(),
            check,
            vec![added.id.clone()],
        )
        .await?;
    let mut cheaper = added.clone();
    cheaper.billed_amount = 40_000;

    let edit = desk.form.edit_procedure(cheaper).await;
    let deletion = desk.form.delete_procedure(&added.id).await;

    assert!(is_edit_refused(edit));
    assert!(is_deletion_refused(deletion));
    Ok(())
}

#[tokio::test]
async fn pro_367_when_the_payment_cannot_be_written_nothing_is() -> anyhow::Result<()> {
    let desk = open().await?;
    let waiting = desk.add(ExpectedPaymentMethod::Fund).await?;
    let paid = desk.add(ExpectedPaymentMethod::Cash).await?;
    sqlx::raw_sql(
        "CREATE TRIGGER no_insert BEFORE INSERT ON bank_transfer
         BEGIN SELECT RAISE(ABORT, 'refused'); END;
         CREATE TRIGGER no_update BEFORE UPDATE ON bank_transfer
         BEGIN SELECT RAISE(ABORT, 'refused'); END;
         CREATE TRIGGER no_delete BEFORE DELETE ON bank_transfer
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .execute(&desk.db.pool)
    .await?;
    let mut dearer = paid.clone();
    dearer.billed_amount = 54_000;
    let procedures = desk.bus.subscribe::<ProcedureUpdated>()?;
    let payments = desk.bus.subscribe::<BankEntryUpdated>()?;

    let in_cash = waiting.clone().expecting(ExpectedPaymentMethod::Cash);
    assert!(desk.form.edit_procedure(in_cash).await.is_err());
    assert!(desk.form.edit_procedure(dearer).await.is_err());
    assert!(desk.form.delete_procedure(&paid.id).await.is_err());
    assert!(desk.add(ExpectedPaymentMethod::Cash).await.is_err());

    assert_eq!(desk.listed(&waiting.id).await?.procedure, waiting);
    assert_eq!(desk.listed(&paid.id).await?.procedure, paid);
    assert_eq!(desk.form.list_procedures().await?.len(), 2);
    assert_eq!(desk.cash().await?, [(day(14), 45_000)]);
    assert_eq!((procedures.len(), payments.len()), (0, 0));
    Ok(())
}

#[tokio::test]
async fn pro_368_the_bank_entries_are_signaled_only_with_a_payment_written() -> anyhow::Result<()> {
    let desk = open().await?;
    let payments = desk.bus.subscribe::<BankEntryUpdated>()?;

    let added = desk.add(ExpectedPaymentMethod::Cash).await?;
    assert_eq!(payments.len(), 1, "recorded");
    let mut dearer = added.clone();
    dearer.billed_amount = 54_000;
    desk.form.edit_procedure(dearer).await?;
    assert_eq!(payments.len(), 2, "corrected");
    desk.form.delete_procedure(&added.id).await?;
    assert_eq!(payments.len(), 3, "removed");

    let mut kept = desk.add(ExpectedPaymentMethod::Cash).await?;
    assert_eq!(payments.len(), 4, "recorded");
    kept.procedure_type_id = "type-2".to_string();
    desk.form.edit_procedure(kept).await?;
    desk.add(ExpectedPaymentMethod::Fund).await?;
    assert_eq!(payments.len(), 4, "no payment written");
    Ok(())
}
