use super::*;
use crate::context::bank::BankAccount;
use crate::use_cases::bank_statement_reconciliation::reconciliation::tests::{
    group, line_on, mapping,
};

fn day(date: &str) -> NaiveDate {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap()
}

fn wire(date: &str, amount: i64, fund_ids: &[&str]) -> RecordedWire {
    RecordedWire {
        date: day(date),
        amount,
        fund_ids: fund_ids.iter().map(|id| id.to_string()).collect(),
    }
}

/// The lines of 06/10/2026, by label and amount, compared with the wires.
fn flags(lines: &[(&str, i64)], wires: &[RecordedWire]) -> Vec<bool> {
    compared(lines, 0, wires).flags
}

fn compared(lines: &[(&str, i64)], unread_count: u32, wires: &[RecordedWire]) -> RecordedLines {
    let lines: Vec<BankStatementCreditLine> = lines
        .iter()
        .map(|(label, amount)| line_on("2026-10-06", label, *amount))
        .collect();
    let mappings = [
        mapping("CPAM", Some("cpam")),
        mapping("MGEN", Some("mgen")),
        mapping("LOYER", None),
    ];
    recorded_lines(&lines, unread_count, &mappings, wires)
}

#[test]
fn bas_055_a_line_is_recorded_by_a_wire_of_its_date_and_amount() {
    for (label, recorded_wire, expected) in [
        ("CPAM", wire("2026-10-06", 60_000, &["cpam"]), true),
        ("CPAM", wire("2026-10-06", 60_000, &[]), true),
        ("CPAM", wire("2026-10-06", 60_000, &["mgen", "cpam"]), true),
        ("CPAM", wire("2026-10-06", 60_000, &["mgen"]), false),
        ("CPAM", wire("2026-10-07", 60_000, &["cpam"]), false),
        ("CPAM", wire("2026-10-06", 60_010, &["cpam"]), false),
        ("INCONNU", wire("2026-10-06", 60_000, &["cpam"]), true),
        ("LOYER", wire("2026-10-06", 60_000, &[]), false),
    ] {
        assert_eq!(
            flags(&[(label, 60_000)], std::slice::from_ref(&recorded_wire)),
            [expected],
            "{label} and {recorded_wire:?}"
        );
    }
}

#[test]
fn bas_055a_wires_of_its_fund_alone_add_up_to_a_line() {
    let line = [("CPAM", 100_000)];
    let part = |amount, funds: &[&str]| wire("2026-10-06", amount, funds);

    let settled_two = [part(60_000, &["cpam"]), part(40_000, &["cpam"])];
    let with_another_fund = [part(60_000, &["cpam"]), part(40_000, &["cpam", "mgen"])];
    let with_one_unlinked = [part(60_000, &["cpam"]), part(40_000, &[])];
    let one_too_many = [
        part(60_000, &["cpam"]),
        part(40_000, &["cpam"]),
        part(5_000, &["cpam"]),
    ];

    assert_eq!(flags(&line, &settled_two), [true]);
    assert_eq!(flags(&line, &with_another_fund), [false]);
    assert_eq!(flags(&line, &with_one_unlinked), [false]);
    assert_eq!(flags(&line, &one_too_many), [false]);
    assert_eq!(flags(&[("INCONNU", 100_000)], &settled_two), [false]);
}

#[test]
fn bas_055a_a_wire_that_is_another_line_is_left_out_of_the_sum() {
    let wires = [
        wire("2026-10-06", 5_000, &["cpam"]),
        wire("2026-10-06", 60_000, &["cpam"]),
        wire("2026-10-06", 40_000, &["cpam"]),
    ];

    assert_eq!(
        flags(&[("CPAM", 100_000), ("CPAM", 5_000)], &wires),
        [true, true]
    );
}

#[test]
fn bas_055b_a_wire_stands_for_one_line_and_a_saved_fund_goes_first() {
    let one = [wire("2026-10-06", 60_000, &["cpam"])];

    assert_eq!(
        flags(&[("CPAM", 60_000), ("CPAM", 60_000)], &one),
        [true, false]
    );
    assert_eq!(
        flags(&[("INCONNU", 60_000), ("CPAM", 60_000)], &one),
        [false, true]
    );
}

#[test]
fn bas_055b_an_unknown_label_goes_before_the_sums() {
    let wires = [
        wire("2026-10-06", 60_000, &["cpam"]),
        wire("2026-10-06", 40_000, &["cpam"]),
    ];

    assert_eq!(
        flags(&[("CPAM", 100_000), ("INCONNU", 40_000)], &wires),
        [false, true]
    );
}

#[test]
fn bas_055b_a_line_leaves_the_unlinked_wire_to_another_fund() {
    let wires = [
        wire("2026-10-06", 60_000, &[]),
        wire("2026-10-06", 60_000, &["cpam"]),
    ];

    assert_eq!(
        flags(&[("CPAM", 60_000), ("MGEN", 60_000)], &wires),
        [true, true]
    );
}

#[test]
fn bas_055f_a_statement_is_already_imported_when_it_brings_nothing_new() {
    let wires = [wire("2026-10-06", 60_000, &["cpam"])];
    let recorded = ("CPAM", 60_000);
    let imported = |lines: &[(&str, i64)], unread| compared(lines, unread, &wires).already_imported;

    assert!(imported(&[recorded, ("LOYER", 9_000)], 0));
    assert!(!imported(&[recorded, ("LOYER", 9_000)], 1));
    assert!(!imported(&[recorded, ("CPAM", 9_000)], 0));
    assert!(!imported(&[recorded, ("INCONNU", 9_000)], 0));
    assert!(!imported(&[("LOYER", 9_000)], 0));
}

#[test]
fn bas_055_the_wires_are_the_funds_of_this_account_alone() {
    let account = |id: &str| BankAccount::restore(id.to_string(), "Compte".to_string(), None);
    let entry = |id: &str, transfer_type, account_id| {
        BankEntry::restore(
            id.to_string(),
            "2026-10-06".to_string(),
            60_000,
            transfer_type,
            account(account_id),
        )
    };
    let entries = vec![
        entry("linked", BankEntryType::FundWire, "acc-1"),
        entry("unlinked", BankEntryType::FundWire, "acc-1"),
        entry("elsewhere", BankEntryType::FundWire, "acc-2"),
        entry("check", BankEntryType::PatientCheck, "acc-1"),
    ];
    let pair = ("grp".to_string(), "linked".to_string());

    let wires = wires_of(
        "acc-1",
        entries,
        &[pair],
        &[group("grp", "cpam", "2026-10-01", 60_000)],
    );

    assert_eq!(
        wires,
        [
            wire("2026-10-06", 60_000, &["cpam"]),
            wire("2026-10-06", 60_000, &[]),
        ]
    );
}
