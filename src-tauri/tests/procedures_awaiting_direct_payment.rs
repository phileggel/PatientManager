//! The procedures that wait for a check, a card payment or cash, and their payment
//! (`docs/spec/core/bank-statement-manual-match.md`, BSM-074, BSM-S3 to BSM-S7;
//! `docs/spec/core/procedure-orchestration.md`, PRO-S20), on an in-memory SQLite database.

#[path = "common/bank.rs"]
mod bank;

#[path = "common/excel_import.rs"]
#[allow(dead_code)]
mod excel_import;

#[path = "common/desk.rs"]
mod desk;
use desk::{day, open, Desk};

use patient_manager_app::context::{
    bank::BankEntryType,
    procedure::{ExpectedPaymentMethod, PaymentMethod, ProcedureStatus, ReadPaymentMethod},
};

/// What the page lists first, in its order.
async fn awaited(desk: &Desk) -> anyhow::Result<Vec<String>> {
    let offered = desk
        .payments
        .get_all_eligible_procedures_for_direct_payment()
        .await?;
    Ok((offered.into_iter())
        .filter(|candidate| candidate.awaits_direct_payment)
        .map(|candidate| candidate.procedure_id)
        .collect())
}

#[tokio::test]
async fn bsm_s3_bsm_071_bsm_074_two_checks_are_paid_in_together() -> anyhow::Result<()> {
    let desk = open().await?;
    let check = ExpectedPaymentMethod::Check;
    let oldest = desk.add_on(day(1), check, 45_000).await?;
    let card = (desk.add_on(day(6), ExpectedPaymentMethod::BankCard, 45_000)).await?;
    let newest = desk.add_on(day(9), check, 30_000).await?;
    assert_eq!(
        awaited(&desk).await?,
        [newest.id.clone(), card.id.clone(), oldest.id.clone()]
    );

    desk.pay(
        BankEntryType::PatientCheck,
        "2026-12-10",
        &[&oldest, &newest],
    )
    .await?;

    let entries = desk.entries.read_all_transfers().await?;
    let recorded: Vec<_> = (entries.iter())
        .map(|entry| (entry.transfer_date, entry.amount))
        .collect();
    assert_eq!(recorded, [(day(10), 75_000)]);
    for paid in [&oldest, &newest] {
        let line = desk.listed(&paid.id).await?;
        assert_eq!(line.procedure.payment_status, ProcedureStatus::DirectlyPaid);
    }
    assert_eq!(awaited(&desk).await?, [card.id]);
    Ok(())
}

#[tokio::test]
async fn bsm_s4_one_of_a_fund_is_offered_apart_and_paid_by_the_same_check() -> anyhow::Result<()> {
    let desk = open().await?;
    let own = desk.add(ExpectedPaymentMethod::Check).await?;
    let of_fund = desk.add(ExpectedPaymentMethod::Fund).await?;
    assert_eq!(awaited(&desk).await?, std::slice::from_ref(&own.id));
    let offered = desk
        .payments
        .get_all_eligible_procedures_for_direct_payment()
        .await?;
    let other = (offered.iter()).find(|candidate| candidate.procedure_id == of_fund.id);
    assert_eq!(
        other.map(|candidate| (candidate.payment_method, candidate.fund_id.as_deref())),
        Some((ReadPaymentMethod::Fund, Some("fund-1")))
    );

    desk.pay(BankEntryType::PatientCheck, "2026-12-20", &[&own, &of_fund])
        .await?;

    for paid in [&own, &of_fund] {
        let line = desk.listed(&paid.id).await?;
        assert_eq!(
            (line.procedure.payment_status, line.procedure.payment_method),
            (ProcedureStatus::DirectlyPaid, PaymentMethod::Check)
        );
    }
    Ok(())
}

#[tokio::test]
async fn bsm_s5_a_cash_payment_deleted_leaves_its_procedure_waiting() -> anyhow::Result<()> {
    let desk = open().await?;
    // PRO-360 — its payment is recorded with it.
    let paid = desk.add(ExpectedPaymentMethod::Cash).await?;
    assert!(awaited(&desk).await?.is_empty());

    for entry in desk.entries.read_all_transfers().await? {
        desk.payments.delete_direct_transfer(entry.id).await?;
    }

    assert_eq!(awaited(&desk).await?, [paid.id]);
    Ok(())
}

#[tokio::test]
async fn bsm_s6_pro_343_a_written_off_one_waits_no_longer_and_can_be_paid() -> anyhow::Result<()> {
    let desk = open().await?;
    let lost = desk.add(ExpectedPaymentMethod::Check).await?;
    (desk.form.context_procedure_service)
        .write_off_procedure(&lost.id, day(18))
        .await?;
    assert!(awaited(&desk).await?.is_empty());
    let offered = (desk.payments)
        .get_all_eligible_procedures_for_direct_payment()
        .await?;
    assert_eq!(offered.len(), 1, "a search still finds it");

    desk.pay(BankEntryType::PatientCheck, "2026-12-20", &[&lost])
        .await?;

    let line = desk.listed(&lost.id).await?;
    assert_eq!(line.procedure.payment_status, ProcedureStatus::DirectlyPaid);
    assert_eq!(line.procedure.written_off_on(), None);
    Ok(())
}

#[tokio::test]
async fn bsm_s7_pro_253_a_check_chosen_in_place_of_the_card_pays_the_procedure(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let added = desk.add(ExpectedPaymentMethod::BankCard).await?;

    (desk.form)
        .edit_procedure(added.clone().expecting(ExpectedPaymentMethod::Check))
        .await?;
    let offered = desk
        .payments
        .get_all_eligible_procedures_for_direct_payment()
        .await?;
    let methods: Vec<_> = offered.iter().map(|c| c.payment_method).collect();
    assert_eq!(methods, [ReadPaymentMethod::Check]);
    desk.pay(BankEntryType::PatientCheck, "2026-12-20", &[&added])
        .await?;

    let line = desk.listed(&added.id).await?;
    assert_eq!(
        (line.procedure.payment_status, line.procedure.payment_method),
        (ProcedureStatus::DirectlyPaid, PaymentMethod::Check)
    );
    Ok(())
}

#[tokio::test]
async fn pro_s20_pro_254_a_check_recorded_by_mistake_leaves_the_fund_as_before(
) -> anyhow::Result<()> {
    let desk = open().await?;
    let of_fund = desk.add(ExpectedPaymentMethod::Fund).await?;
    let entry = desk
        .pay(BankEntryType::PatientCheck, "2026-12-20", &[&of_fund])
        .await?;
    let paid = desk.listed(&of_fund.id).await?;
    assert_eq!(paid.payment.method, ReadPaymentMethod::Check);

    desk.payments.delete_direct_transfer(entry).await?;

    let line = desk.listed(&of_fund.id).await?;
    assert_eq!(line.procedure.payment_status, ProcedureStatus::Created);
    assert_eq!(line.payment.method, ReadPaymentMethod::Fund);
    assert!(awaited(&desk).await?.is_empty());
    Ok(())
}
