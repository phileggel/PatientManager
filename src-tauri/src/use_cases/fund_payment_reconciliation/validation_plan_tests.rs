use std::sync::Arc;

use chrono::NaiveDate;

use super::*;
use crate::context::patient::test_helpers::make_patient_with_id;
use crate::context::patient::{MockPatientRepository, PatientService};
use crate::shared::event_bus::EventBus;
use crate::use_cases::fund_payment_reconciliation::{NormalizedPdfLine, SplitPart};

const HELD: &str = "1234567890123";
const FREE: &str = "2222222222222";

fn line(ssn: &str) -> NormalizedPdfLine {
    let day = NaiveDate::from_ymd_opt(2026, 4, 5).expect("a real date");
    NormalizedPdfLine {
        line_index: 1,
        payment_date: day,
        invoice_number: "F-1".to_string(),
        fund_name: "CPAM n° 75".to_string(),
        patient_name: "Nom Prenom".to_string(),
        ssn: ssn.to_string(),
        nature: "SEANCE".to_string(),
        procedure_start_date: day,
        procedure_end_date: day,
        amount: -40_000,
        is_period: false,
    }
}

#[test]
fn line_ssns_are_those_of_the_creations_splits_and_links() {
    let created = line("1111111111111");
    let corrections = [
        AutoCorrection::CreateProcedure {
            line_index: created.line_index,
            ssn: created.ssn,
            patient_name: created.patient_name,
            procedure_date: created.procedure_start_date,
            billed_amount: 10_000,
            pdf_fund_label: created.fund_name,
        },
        AutoCorrection::SplitIntoProcedures {
            line: line(HELD),
            parts: vec![SplitPart {
                procedure_date: "2026-04-05".to_string(),
                billed_amount: Some(-40_000),
            }],
        },
        AutoCorrection::LinkRefund {
            line: line(FREE),
            source_procedure_id: "source".to_string(),
        },
        AutoCorrection::LinkProcedure {
            line_index: 4,
            procedure_id: "linked".to_string(),
            pdf_ssn: "3333333333333".to_string(),
            pdf_fund_label: "CPAM n° 75".to_string(),
            pdf_amount: 60_000,
            payment_date: created.payment_date,
        },
        AutoCorrection::AmountMismatch {
            procedure_id: "other".to_string(),
            pdf_amount: 1,
        },
    ];

    assert_eq!(
        ValidationPlan::line_ssns(&corrections),
        ["1111111111111", HELD, FREE, "3333333333333"]
    );
}

#[tokio::test]
async fn the_holders_of_the_ssns_are_read_once_and_never_again() -> anyhow::Result<()> {
    let mut patients = MockPatientRepository::new();
    patients
        .expect_find_patients_by_ssns()
        .times(1)
        .withf(|ssns| ssns == [HELD, FREE])
        .returning(|_| Ok(vec![make_patient_with_id("held")]));
    let patients = PatientService::new(Arc::new(patients), Arc::new(EventBus::new()));
    let mut plan = ValidationPlan::default();

    plan.read_holders(vec![FREE, HELD, FREE], &patients).await?;
    plan.read_holders(vec![HELD, FREE], &patients).await?;

    assert_eq!(
        plan.stored_holder(HELD, &patients).await?,
        Some("held".to_string())
    );
    assert_eq!(plan.stored_holder(FREE, &patients).await?, None);
    Ok(())
}
