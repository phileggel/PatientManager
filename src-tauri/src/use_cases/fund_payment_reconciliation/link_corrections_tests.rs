use std::sync::Arc;

use super::*;
use crate::context::fund::{
    FundPaymentService, FundService, MockFundPaymentRepository, MockFundRepository,
};
use crate::context::patient::MockPatientRepository;
use crate::context::procedure::{
    MockProcedureRepository, PaymentMethod, ProcedureService, ProcedureStatus,
};
use crate::shared::event_bus::EventBus;
use crate::use_cases::fund_payment_reconciliation::uow::{
    StatementValidationOperation, StatementValidationTransactionManager,
};

/// Planning writes nothing.
struct NoWrite;

#[async_trait::async_trait]
impl StatementValidationTransactionManager for NoWrite {
    async fn run(&self, _: StatementValidationOperation) -> anyhow::Result<()> {
        anyhow::bail!("planning asked for a write")
    }
}

fn orchestrator(
    funds: MockFundRepository,
    procedures: MockProcedureRepository,
) -> FundPaymentReconciliationOrchestrator {
    let bus = Arc::new(EventBus::new());
    FundPaymentReconciliationOrchestrator::new(
        Arc::new(FundService::new(Arc::new(funds), bus.clone())),
        Arc::new(ProcedureService::new(Arc::new(procedures), bus.clone())),
        Arc::new(FundPaymentService::new(
            Arc::new(MockFundPaymentRepository::new()),
            bus,
        )),
        Arc::new(NoWrite),
    )
}

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 15).expect("a real date")
}

/// A paid procedure of a patient of its own.
fn paid_source(id: &str) -> Procedure {
    Procedure::restore(
        id.to_string(),
        format!("patient of {id}"),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        day(),
        40_000,
        PaymentMethod::None,
        None,
        None,
        Some(40_000),
        ProcedureStatus::FundPaid,
    )
}

fn link(line_index: u32, source: &str) -> AutoCorrection {
    AutoCorrection::LinkRefund {
        line: NormalizedPdfLine {
            line_index,
            payment_date: day(),
            invoice_number: "F-1".to_string(),
            fund_name: "CPAM n° 75".to_string(),
            patient_name: "Nom Prenom".to_string(),
            ssn: "1234567890123".to_string(),
            nature: "SEANCE".to_string(),
            procedure_start_date: day(),
            procedure_end_date: day(),
            amount: -40_000,
            is_period: false,
        },
        source_procedure_id: source.to_string(),
    }
}

/// BE-28 — however many lines are linked, their sources are read once, the
/// patients of these sources once, and the holders of the lines' SSNs once.
#[tokio::test]
async fn two_linked_lines_read_their_sources_patients_and_ssns_once() -> anyhow::Result<()> {
    let mut funds = MockFundRepository::new();
    funds
        .expect_find_fund_by_identifier()
        .returning(|_| Ok(None));
    let mut procedures = MockProcedureRepository::new();
    procedures
        .expect_read_procedures_by_ids()
        .times(1)
        .returning(|ids| Ok(ids.iter().map(|id| paid_source(id)).collect()));
    let mut patients = MockPatientRepository::new();
    patients
        .expect_read_patients_by_ids()
        .times(1)
        .returning(|_| Ok(vec![]));
    patients
        .expect_find_patients_by_ssns()
        .times(1)
        .returning(|_| Ok(vec![]));
    let patients = PatientService::new(Arc::new(patients), Arc::new(EventBus::new()));
    let mut plan = ValidationPlan::default();

    orchestrator(funds, procedures)
        .plan_refund_links(
            &mut plan,
            &[link(1, "source-1"), link(2, "source-2")],
            &patients,
        )
        .await?;

    let sources: Vec<&str> = (plan.refund_links.iter())
        .map(|planned| planned.source.id.as_str())
        .collect();
    assert_eq!(sources, ["source-1", "source-2"]);
    Ok(())
}
