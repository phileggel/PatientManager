// Each integration-test binary uses only some of these helpers.
#![allow(dead_code)]

//! A practice's desk: the procedures' form and the direct payments, on one in-memory SQLite
//! database. The binary that includes it declares `bank` and `excel_import` too.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        bank::{BankEntryService, BankEntryType},
        fund::{FundPaymentService, SqliteFundPaymentRepository, SqliteFundRepository},
        patient::SqlitePatientRepository,
        procedure::{
            ExpectedPaymentMethod, ListedProcedure, Procedure, ProcedureService,
            SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::{
        bank_manual_match::BankManualMatchOrchestrator,
        procedure_orchestration::{CreateProcedureRequest, ProcedureOrchestrationService},
    },
};

use crate::{
    bank::{bank_entries, bank_links},
    excel_import::{build_ctx, Ctx},
};

pub struct Desk {
    pub form: ProcedureOrchestrationService,
    pub payments: BankManualMatchOrchestrator,
    pub entries: Arc<BankEntryService>,
    pub bus: Arc<EventBus>,
    pub db: Ctx,
}

pub fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).expect("a real date")
}

pub async fn open() -> anyhow::Result<Desk> {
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
    pub async fn add(&self, method: ExpectedPaymentMethod) -> anyhow::Result<Procedure> {
        self.add_billed(method, 45_000).await
    }

    pub async fn add_billed(
        &self,
        method: ExpectedPaymentMethod,
        billed_amount: i64,
    ) -> anyhow::Result<Procedure> {
        self.add_on(day(14), method, billed_amount).await
    }

    pub async fn add_on(
        &self,
        procedure_date: NaiveDate,
        method: ExpectedPaymentMethod,
        billed_amount: i64,
    ) -> anyhow::Result<Procedure> {
        let request = CreateProcedureRequest {
            patient_id: "patient-1".to_string(),
            fund_id: Some("fund-1".to_string()),
            procedure_type_id: "type-1".to_string(),
            procedure_date,
            billed_amount,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            expected_payment_method: method,
            is_confirmed: true,
        };
        Ok(self.form.create_procedure(request).await?)
    }

    pub async fn listed(&self, id: &str) -> anyhow::Result<ListedProcedure> {
        let listed = self.form.list_procedures().await?;
        let found = listed.into_iter().find(|line| line.procedure.id == id);
        found.ok_or_else(|| anyhow::anyhow!("no procedure {id}"))
    }

    /// One payment of `procedures`, dated `date` (ISO); its identifier.
    pub async fn pay(
        &self,
        method: BankEntryType,
        date: &str,
        procedures: &[&Procedure],
    ) -> anyhow::Result<String> {
        let ids = procedures.iter().map(|p| p.id.clone()).collect();
        let recorded = self
            .payments
            .create_direct_transfer(String::new(), date.to_string(), method, ids)
            .await?;
        Ok(recorded.transfer_id)
    }
}
