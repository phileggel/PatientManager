use super::*;

fn procedure(status: ProcedureStatus, reconciled_on: Option<NaiveDate>) -> Procedure {
    Procedure::restore(
        "id".to_string(),
        "patient".to_string(),
        Some("fund".to_string()),
        "type".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        50_000,
        PaymentMethod::None,
        reconciled_on,
        None,
        Some(30_000),
        status,
    )
}

#[test]
fn bas_071_115_each_status_is_settled_as_the_line_says() {
    let line = NaiveDate::from_ymd_opt(2026, 1, 20);
    let earlier = NaiveDate::from_ymd_opt(2026, 1, 18);
    for (status, reconciled_on, settled, paid, stage_1) in [
        (
            ProcedureStatus::Reconciled,
            earlier,
            ProcedureStatus::FundPaid,
            50_000,
            earlier,
        ),
        (
            ProcedureStatus::PartiallyReconciled,
            earlier,
            ProcedureStatus::PartiallyFundPaid,
            30_000,
            earlier,
        ),
        (
            ProcedureStatus::Created,
            None,
            ProcedureStatus::FundPaid,
            50_000,
            line,
        ),
    ] {
        let result = procedure(status, reconciled_on).settle_by_statement(line.unwrap());

        assert_eq!(result.payment_status, settled);
        assert_eq!(result.paid_amount, Some(paid));
        assert_eq!(result.fund_reconciliation_date, stage_1);
        assert_eq!(result.confirmed_payment_date, line);
        assert_eq!(result.payment_method, PaymentMethod::BankTransfer);
    }
}

#[test]
fn bas_071_an_overpaid_procedure_is_left_as_it_is() {
    let overpaid = procedure(ProcedureStatus::Overpaid, None);
    let line = NaiveDate::from_ymd_opt(2026, 1, 20).unwrap();

    assert_eq!(overpaid.clone().settle_by_statement(line), overpaid);
}

#[test]
fn fpa_300_an_announced_payment_is_not_received_yet() {
    let paid_on = NaiveDate::from_ymd_opt(2026, 2, 5).unwrap();
    for (status, reconciled, paid) in [
        (
            ProcedureStatus::Created,
            ProcedureStatus::Reconciled,
            50_000,
        ),
        (
            ProcedureStatus::PartiallyReconciled,
            ProcedureStatus::PartiallyReconciled,
            30_000,
        ),
    ] {
        let mut imported = procedure(status, None);
        imported.confirmed_payment_date = NaiveDate::from_ymd_opt(2026, 1, 10);

        let result = imported.reconcile_with_fund_payment(paid_on);

        assert_eq!(result.payment_status, reconciled);
        assert_eq!(result.paid_amount, Some(paid));
        assert_eq!(result.fund_reconciliation_date, Some(paid_on));
        assert_eq!(result.confirmed_payment_date, None);
    }
}
