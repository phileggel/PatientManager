//! A procedure's edit saved with its payment, by check or by card
//! (`docs/spec/core/procedure-orchestration.md`, PRO-257 to PRO-257B;
//! `docs/spec/surfaces/frontend/procedure.md`, PRC-S13 to PRC-S16), on an in-memory SQLite
//! database.

#[path = "common/bank.rs"]
mod bank;

#[path = "common/excel_import.rs"]
#[allow(dead_code)]
mod excel_import;

#[path = "common/desk.rs"]
mod desk;
use desk::{day, open, Desk};

use patient_manager_app::{
    context::{
        bank::BankEntryType,
        procedure::{
            ExpectedPaymentMethod, PaymentMethod, Procedure, ProcedureError, ProcedureStatus,
        },
    },
    shared::event_bus::{BankEntryUpdated, ProcedureUpdated},
    use_cases::procedure_orchestration::{ProcedureOrchestrationError, ProcedureOrchestrationTask},
};

type Payments = Vec<(BankEntryType, chrono::NaiveDate, i64)>;

async fn payments(desk: &Desk) -> anyhow::Result<Payments> {
    let entries = desk.entries.read_all_transfers().await?;
    Ok((entries.iter())
        .map(|entry| (entry.transfer_type, entry.transfer_date, entry.amount))
        .collect())
}

async fn recorded(desk: &Desk, id: &str) -> anyhow::Result<Procedure> {
    Ok(desk.listed(id).await?.procedure)
}

#[tokio::test]
async fn prc_s13_pro_257_the_check_pays_the_amount_typed() -> anyhow::Result<()> {
    let desk = open().await?;
    let mut typed = desk.add(ExpectedPaymentMethod::Check).await?;
    typed.billed_amount = 50_000;

    desk.form
        .edit_and_pay_procedure(typed.clone(), day(20))
        .await?;

    let paid = recorded(&desk, &typed.id).await?;
    assert_eq!(
        (paid.billed_amount, paid.payment_status, paid.payment_method),
        (50_000, ProcedureStatus::DirectlyPaid, PaymentMethod::Check)
    );
    assert_eq!(
        payments(&desk).await?,
        [(BankEntryType::PatientCheck, day(20), 50_000)]
    );
    Ok(())
}

#[tokio::test]
async fn prc_s15_pro_257_a_card_in_place_of_the_fund() -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Fund).await?;

    desk.form
        .edit_and_pay_procedure(
            added.clone().expecting(ExpectedPaymentMethod::BankCard),
            day(20),
        )
        .await?;

    let paid = recorded(&desk, &added.id).await?;
    assert_eq!(
        (paid.payment_status, paid.payment_method),
        (ProcedureStatus::DirectlyPaid, PaymentMethod::BankCard)
    );
    assert_eq!(
        payments(&desk).await?,
        [(BankEntryType::PatientCreditCard, day(20), 45_000)]
    );
    Ok(())
}

#[tokio::test]
async fn pro_257_it_is_the_payment_the_direct_payments_would_record() -> anyhow::Result<()> {
    let desk = open().await?;
    let here = desk.add(ExpectedPaymentMethod::Check).await?;
    let there = desk.add(ExpectedPaymentMethod::Check).await?;

    // The edit changes nothing (PRO-255), and the payment is recorded all the same.
    desk.form
        .edit_and_pay_procedure(here.clone(), day(20))
        .await?;
    desk.pay(BankEntryType::PatientCheck, "2026-12-20", &[&there])
        .await?;

    let mut expected = recorded(&desk, &there.id).await?;
    expected.id.clone_from(&here.id);
    assert_eq!(recorded(&desk, &here.id).await?, expected);
    let recorded_twice = (BankEntryType::PatientCheck, day(20), 45_000);
    assert_eq!(payments(&desk).await?, [recorded_twice, recorded_twice]);
    Ok(())
}

#[tokio::test]
async fn pro_257_pro_343_a_written_off_one_paid_is_no_longer_lost() -> anyhow::Result<()> {
    let desk = open().await?;
    let lost = desk.add(ExpectedPaymentMethod::Check).await?;
    (desk.form.context_procedure_service)
        .write_off_procedure(&lost.id, day(18))
        .await?;

    desk.form
        .edit_and_pay_procedure(lost.clone(), day(20))
        .await?;

    assert_eq!(recorded(&desk, &lost.id).await?.written_off_on(), None);
    Ok(())
}

#[tokio::test]
async fn pro_257a_only_a_check_or_a_card_is_recorded() -> anyhow::Result<()> {
    let desk = open().await?;
    let of_fund = desk.add(ExpectedPaymentMethod::Fund).await?;

    for method in [ExpectedPaymentMethod::Fund, ExpectedPaymentMethod::Cash] {
        let mut sent = of_fund.clone().expecting(method);
        // Judged before an unknown procedure is.
        sent.id = "unknown".to_string();
        let refused = desk.form.edit_and_pay_procedure(sent, day(20)).await;
        assert!(
            matches!(
                refused,
                Err(ProcedureOrchestrationError::Task(
                    ProcedureOrchestrationTask::PaymentMethodNotRecordable
                ))
            ),
            "{refused:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn pro_257a_an_unknown_type_is_refused_before_an_amount_of_zero() -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Check).await?;
    let mut free = added.clone();
    free.billed_amount = 0;
    let mut unknown_type = free.clone();
    unknown_type.procedure_type_id = "unknown".to_string();

    let first = desk
        .form
        .edit_and_pay_procedure(unknown_type, day(20))
        .await;
    let then = desk.form.edit_and_pay_procedure(free, day(20)).await;

    assert!(
        matches!(
            first,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::ProcedureTypeNotFound { .. }
            ))
        ),
        "{first:?}"
    );
    assert!(
        matches!(
            then,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::PaymentAmountNotPositive
            ))
        ),
        "{then:?}"
    );
    assert_eq!(recorded(&desk, &added.id).await?, added);
    assert!(payments(&desk).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn pro_257a_bsm_039_a_paid_one_is_not_paid_again() -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Check).await?;
    desk.form
        .edit_and_pay_procedure(added.clone(), day(20))
        .await?;

    let again = desk.form.edit_and_pay_procedure(added, day(21)).await;

    assert!(
        matches!(
            again,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::ProcedureStatusNotCreated { .. }
            ))
        ),
        "{again:?}"
    );
    assert_eq!(payments(&desk).await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn pro_257a_pro_190_one_paid_by_its_own_cash_is_not_paid_again() -> anyhow::Result<()> {
    let desk = open().await?;
    let paid = desk.add(ExpectedPaymentMethod::Cash).await?;

    let by_check = paid.clone().expecting(ExpectedPaymentMethod::Check);
    let again = desk.form.edit_and_pay_procedure(by_check, day(20)).await;

    assert!(
        matches!(
            again,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::ProcedureStatusNotCreated { .. }
            ))
        ),
        "{again:?}"
    );
    assert_eq!(payments(&desk).await?.len(), 1);
    assert_eq!(recorded(&desk, &paid.id).await?, paid);
    Ok(())
}

#[tokio::test]
async fn pro_257b_each_change_is_signaled_once_and_a_refusal_signals_none() -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Check).await?;
    let mut free = added.clone();
    free.billed_amount = 0;
    let procedures = desk.bus.subscribe::<ProcedureUpdated>()?;
    let entries = desk.bus.subscribe::<BankEntryUpdated>()?;

    let refused = desk.form.edit_and_pay_procedure(free, day(20)).await;
    assert!(refused.is_err());
    assert_eq!((procedures.len(), entries.len()), (0, 0));

    desk.form.edit_and_pay_procedure(added, day(20)).await?;
    assert_eq!((procedures.len(), entries.len()), (1, 1));
    Ok(())
}

#[tokio::test]
async fn pro_257b_when_the_payment_cannot_be_written_nothing_is() -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::Check).await?;
    let mut typed = added.clone();
    typed.billed_amount = 50_000;
    sqlx::query(
        "CREATE TRIGGER no_payment BEFORE INSERT ON bank_transfer
         BEGIN SELECT RAISE(ABORT, 'no payment'); END",
    )
    .execute(&desk.db.pool)
    .await?;

    let failed = desk.form.edit_and_pay_procedure(typed, day(20)).await;

    assert!(failed.is_err());
    assert_eq!(recorded(&desk, &added.id).await?, added);
    Ok(())
}
