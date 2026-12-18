use super::ProcedureStatus::{self, *};

fn those(hold: fn(ProcedureStatus) -> bool) -> Vec<ProcedureStatus> {
    ProcedureStatus::ALL
        .into_iter()
        .filter(|status| hold(*status))
        .collect()
}

/// REF-257
#[test]
fn only_the_two_sides_of_a_refund_hold_their_group() {
    assert_eq!(
        those(ProcedureStatus::holds_its_group),
        [Overpaid, OverpaymentRefund]
    );
}
