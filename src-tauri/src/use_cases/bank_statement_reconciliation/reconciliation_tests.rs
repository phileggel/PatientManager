use super::*;
use crate::context::fund::{FundPaymentGroup, FundPaymentGroupStatus};

fn fund(id: &str, identifier: &str, name: &str) -> Fund {
    Fund {
        id: id.to_string(),
        fund_identifier: identifier.to_string(),
        name: name.to_string(),
        temp_id: None,
    }
}

fn group(id: &str, fund_id: &str, date: &str, amount: i64) -> FundPaymentGroup {
    FundPaymentGroup::restore(
        id.to_string(),
        fund_id.to_string(),
        NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
        amount,
        Vec::new(),
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    )
}

/// Shared empty pool for tests where open procedures play no role.
// reviewer-backend FP: the OnceLock's 'static borrow keeps 9 struct-literal
// call sites binding-free — per-site `let`s add ceremony, not clarity.
fn no_open_procedures(
) -> &'static HashMap<String, Vec<crate::context::procedure::OpenProcedureCandidate>> {
    static EMPTY: std::sync::OnceLock<
        HashMap<String, Vec<crate::context::procedure::OpenProcedureCandidate>>,
    > = std::sync::OnceLock::new();
    EMPTY.get_or_init(HashMap::new)
}

// A `LinkFund` correction referencing a fund id absent from the known funds
// is rejected with `FundNotFound`, leaving compute_reconciliation to surface the
// typed error rather than silently linking a phantom fund.
#[test]
fn link_fund_to_unknown_fund_returns_fund_not_found() {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let funds = vec![fund("fund-1", "1", "CPAM Paris")];
    let repos = BankStatementReconciliationRepos {
        mappings: &[],
        groups: &[],
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let corrections = vec![BankStatementCorrection::LinkFund {
        bank_label: "CPAM93".to_string(),
        assignment: FundAssignment::Fund {
            fund_id: "fund-unknown".to_string(),
        },
    }];

    let err = compute_reconciliation(&parse_result, &repos, &corrections)
        .expect_err("LinkFund to an unknown fund must be rejected");
    assert!(matches!(
        err,
        BankStatementReconciliationError::Fund(FundError::FundNotFound)
    ));
}

// BAS-032 §1 — an unmapped label "CPAM93" resolves to the fund whose
// fund_identifier is exactly "93" via prefixed extraction.
#[test]
fn suggest_fund_prefixed_extraction_matches_identifier() {
    let funds = vec![
        fund("fund-93", "93", "CPAM Seine-Saint-Denis"),
        fund("fund-75", "75", "CPAM Paris"),
    ];
    let (id, name) = suggest_fund("CPAM93", &funds);
    assert_eq!(id.as_deref(), Some("fund-93"));
    assert_eq!(name.as_deref(), Some("CPAM Seine-Saint-Denis"));
}

// BAS-032 §2 — when no prefixed identifier matches, the name-match fallback
// (score ≥ 3) selects the best-scoring fund.
#[test]
fn suggest_fund_name_match_fallback() {
    let funds = vec![fund("fund-mut", "999", "MUTUELLE GENERALE")];
    let (id, _) = suggest_fund("MUTUELLEGENERALEEDUCATION", &funds);
    assert_eq!(id.as_deref(), Some("fund-mut"));
}

// BAS-032 — a label that neither carries a matching identifier nor scores ≥3
// against any fund name yields no suggestion.
#[test]
fn suggest_fund_no_match_returns_none() {
    let funds = vec![fund("fund-75", "75", "CPAM Paris")];
    let (id, name) = suggest_fund("XY", &funds);
    assert_eq!(id, None);
    assert_eq!(name, None);
}

// BAS-032 §1 — a space between the prefix and the digits ("CPAM 93") still
// resolves via prefixed extraction.
#[test]
fn suggest_fund_prefixed_extraction_tolerates_space() {
    let funds = vec![
        fund("fund-93", "93", "CPAM Seine-Saint-Denis"),
        fund("fund-75", "75", "CPAM Paris"),
    ];
    let (id, _) = suggest_fund("CPAM 93", &funds);
    assert_eq!(id.as_deref(), Some("fund-93"));
}

// BAS-032 §2 — the name-match fallback normalizes spaces on the label side
// too ("HARMONIE MUTUELLE" vs fund "Harmonie Mutuelle").
#[test]
fn suggest_fund_name_match_normalizes_label_spaces() {
    let funds = vec![fund("fund-harm", "999", "Harmonie Mutuelle")];
    let (id, _) = suggest_fund("HARMONIE MUTUELLE VIREMENT", &funds);
    assert_eq!(id.as_deref(), Some("fund-harm"));
}

// BAS-032 §2 — a fallback tie between two funds suppresses the suggestion
// instead of guessing the first one.
#[test]
fn suggest_fund_tie_suppresses_suggestion() {
    // No identifier matches "930" — both names tie on the "CPAM" prefix.
    let funds = vec![
        fund("fund-75", "75", "CPAM Paris"),
        fund("fund-93", "93", "CPAM Seine-Saint-Denis"),
    ];
    let (id, name) = suggest_fund("CPAM 930", &funds);
    assert_eq!(id, None);
    assert_eq!(name, None);
}

// BAS-032 — the heuristic suggestion flows through finalize_line onto the
// wire for an unmapped (needs-link) line.
#[test]
fn unmapped_line_carries_heuristic_suggestion() {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let funds = vec![fund("fund-93", "93", "CPAM Seine-Saint-Denis")];
    let repos = BankStatementReconciliationRepos {
        mappings: &[],
        groups: &[],
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(&parse_result, &repos, &[]).unwrap();
    let line = &recon.lines[0];
    assert_eq!(line.status, BankStatementLineStatus::NeedsLink);
    assert_eq!(line.suggested_fund_id.as_deref(), Some("fund-93"));
    assert_eq!(
        line.suggested_fund_name.as_deref(),
        Some("CPAM Seine-Saint-Denis")
    );
}

// BAS-051 — the auto-match tolerance boundary: a group at D+15 (bank date
// 15 days after the group's date) auto-matches; at D+16 it does not.
#[test]
fn auto_match_accepts_d15_and_rejects_d16() {
    let mappings = vec![BankFundLabelMapping {
        id: "map-1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-93".to_string()),
    }];
    let funds = vec![fund("fund-93", "93", "CPAM Seine-Saint-Denis")];
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };

    // D+15 (2025-12-31) — inside the window: auto-matched.
    let groups_d15 = vec![group("grp-d15", "fund-93", "2025-12-31", 100_000)];
    let repos_d15 = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups_d15,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let recon = compute_reconciliation(&parse_result, &repos_d15, &[]).unwrap();
    assert_eq!(recon.lines[0].status, BankStatementLineStatus::Matched);

    // D+16 (2025-12-30) — beyond the auto window: no auto-match, but the
    // group IS offered as a manual candidate (BAS-051 manual path is not
    // date-bounded) → NeedsGroup, not Unresolved.
    let groups_d16 = vec![group("grp-d16", "fund-93", "2025-12-30", 100_000)];
    let repos_d16 = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups_d16,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let recon = compute_reconciliation(&parse_result, &repos_d16, &[]).unwrap();
    assert_eq!(recon.lines[0].status, BankStatementLineStatus::NeedsGroup);
    assert!(recon.lines[0].assigned_group_ids.is_empty());
}

// BAS-051/068/090 — an old payment (far beyond the auto window) is offered
// as a manual candidate and assignable; the human is the judge.
#[test]
fn old_payment_is_offered_and_assignable() {
    let mappings = vec![BankFundLabelMapping {
        id: "map-1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-93".to_string()),
    }];
    let funds = vec![fund("fund-93", "93", "CPAM Seine-Saint-Denis")];
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-02-20".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    // Paid 40 days before the bank credit.
    let groups = vec![group("grp-old", "fund-93", "2026-01-11", 100_000)];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(&parse_result, &repos, &[]).unwrap();
    assert_eq!(recon.lines[0].status, BankStatementLineStatus::NeedsGroup);
    assert_eq!(recon.lines[0].candidate_groups[0].group_id, "grp-old");

    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["grp-old".to_string()],
    }];
    let recon = compute_reconciliation(&parse_result, &repos, &corrections)
        .expect("an old payment must be manually assignable (amended BAS-051)");
    assert_eq!(recon.lines[0].status, BankStatementLineStatus::Matched);
}

/// One CPAM93 line an in-window group of fund-93 would auto-match, one line of
/// a label not linked yet: the shape of the BAS-062 / BAS-066 override cases.
fn override_case() -> (
    BankStatementParseResult,
    Vec<BankFundLabelMapping>,
    Vec<crate::context::fund::Fund>,
    Vec<FundPaymentGroup>,
) {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-16".to_string(),
                label: "CPAM93".to_string(),
                amount: 100_000,
            },
            BankStatementCreditLine {
                date: "2026-01-17".to_string(),
                label: "MGEN".to_string(),
                amount: 50_000,
            },
        ],
        total_credits: 150_000,
        unparsed_count: 0,
    };
    let mappings = vec![BankFundLabelMapping {
        id: "map-1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-93".to_string()),
    }];
    let funds = vec![
        fund("fund-93", "93", "CPAM Seine-Saint-Denis"),
        fund("fund-77", "77", "CPAM Seine-et-Marne"),
        fund("fund-mgen", "mgen", "MGEN"),
    ];
    let groups = vec![
        group("grp-93", "fund-93", "2026-01-14", 100_000),
        group("grp-77", "fund-77", "2026-01-14", 100_000),
    ];
    (parse_result, mappings, funds, groups)
}

fn link(label: &str, fund_id: &str) -> BankStatementCorrection {
    BankStatementCorrection::LinkFund {
        bank_label: label.to_string(),
        assignment: FundAssignment::Fund {
            fund_id: fund_id.to_string(),
        },
    }
}

fn after_corrections(corrections: &[BankStatementCorrection]) -> BankStatementLine {
    let (parse_result, mappings, funds, groups) = override_case();
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    compute_reconciliation(&parse_result, &repos, corrections)
        .unwrap()
        .lines
        .remove(0)
}

fn unassign() -> BankStatementCorrection {
    BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: Vec::new(),
    }
}

#[test]
fn bas_062a_an_unassigned_line_stays_unassigned_after_another_label_is_linked() {
    let line = after_corrections(&[unassign(), link("MGEN", "fund-mgen")]);
    assert!(line.assigned_group_ids.is_empty());
    assert_eq!(line.status, BankStatementLineStatus::NeedsGroup);
}

#[test]
fn bas_062a_a_line_left_aside_stays_aside_after_another_label_is_linked() {
    let line = after_corrections(&[
        unassign(),
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
        link("MGEN", "fund-mgen"),
    ]);
    assert!(line.assigned_group_ids.is_empty());
    assert_eq!(line.covered_amount, 0);
    assert!(line.remainder_acknowledged);
}

#[test]
fn bas_062a_an_empty_procedure_assignment_stays_after_another_label_is_linked() {
    let line = after_corrections(&[
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: Vec::new(),
        },
        link("MGEN", "fund-mgen"),
    ]);
    assert!(line.assigned_group_ids.is_empty());
    assert!(line.assigned_procedure_ids.is_empty());
    assert_eq!(line.status, BankStatementLineStatus::NeedsGroup);
}

#[test]
fn bas_062a_relinking_the_same_fund_keeps_the_line_unassigned() {
    let line = after_corrections(&[unassign(), link("CPAM93", "fund-93")]);
    assert!(line.assigned_group_ids.is_empty());
}

// BAS-066 (owner, 2026-11-15) — a link to a different fund starts the line
// again: the hold ends and the auto-match runs under the new fund.
#[test]
fn bas_066b_relinking_a_different_fund_ends_an_unassign_hold() {
    let line = after_corrections(&[unassign(), link("CPAM93", "fund-77")]);
    assert_eq!(line.assigned_group_ids, vec!["grp-77".to_string()]);
    assert_eq!(line.status, BankStatementLineStatus::Matched);
}

#[test]
fn bas_066b_a_line_left_aside_starts_again_after_a_relink_to_a_different_fund() {
    let line = after_corrections(&[
        unassign(),
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
        link("CPAM93", "fund-77"),
    ]);
    assert_eq!(line.assigned_group_ids, vec!["grp-77".to_string()]);
    assert!(!line.remainder_acknowledged);
}

#[test]
fn bas_066b_a_line_left_aside_by_procedure_scope_starts_again_after_a_relink() {
    let line = after_corrections(&[
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: Vec::new(),
        },
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
        link("CPAM93", "fund-77"),
    ]);
    assert_eq!(line.assigned_group_ids, vec!["grp-77".to_string()]);
    assert!(!line.remainder_acknowledged);
}

#[test]
fn bas_062a_a_relink_that_drops_the_procedures_ends_the_hold() {
    let (parse_result, mappings, funds, groups) = override_case();
    let open_procedures = one_fund_open_procedures(
        "fund-93",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = [
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: vec!["proc-1".to_string()],
        },
        link("CPAM93", "fund-77"),
    ];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();

    assert!(recon.lines[0].assigned_procedure_ids.is_empty());
    assert_eq!(
        recon.lines[0].assigned_group_ids,
        vec!["grp-77".to_string()]
    );
}

#[test]
fn bas_123a_an_acknowledgment_alone_leaves_the_auto_match() {
    let line = after_corrections(&[BankStatementCorrection::AcknowledgeRemainder {
        line_id: "line-0".to_string(),
    }]);
    assert_eq!(line.assigned_group_ids, vec!["grp-93".to_string()]);
}

/// BAS-066D (#741) — a line acknowledged alone, then auto-matched by a later link,
/// drops its acknowledgment, as an assignment does (BAS-066A, BAS-113).
#[test]
fn bas_066d_an_auto_match_clears_a_lone_acknowledgment() {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-16".to_string(),
                label: "CPAM93".to_string(),
                amount: 100_000,
            },
            // One day from the group, against two, so the auto-match gives
            // it the group first (offsets nearest first, BAS-052).
            BankStatementCreditLine {
                date: "2026-01-15".to_string(),
                label: "MGEN".to_string(),
                amount: 100_000,
            },
        ],
        total_credits: 200_000,
        unparsed_count: 0,
    };
    let mappings: Vec<BankFundLabelMapping> = ["CPAM93", "MGEN"]
        .iter()
        .enumerate()
        .map(|(i, label)| BankFundLabelMapping {
            id: format!("map-{i}"),
            bank_account_id: "acc-1".to_string(),
            bank_label: (*label).to_string(),
            fund_id: Some("fund-93".to_string()),
        })
        .collect();
    let funds = vec![fund("fund-93", "93", "CPAM Seine-Saint-Denis")];
    let groups = vec![group("grp-93", "fund-93", "2026-01-14", 100_000)];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let corrections = [
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
        // Rejecting MGEN frees grp-93; the re-run auto-match gives it to line-0.
        BankStatementCorrection::LinkFund {
            bank_label: "MGEN".to_string(),
            assignment: FundAssignment::Rejected,
        },
    ];

    let line = compute_reconciliation(&parse_result, &repos, &corrections)
        .unwrap()
        .lines
        .remove(0);

    assert_eq!(line.assigned_group_ids, vec!["grp-93".to_string()]);
    assert!(!line.remainder_acknowledged);
}

#[test]
fn bas_064a_a_group_assignment_replaces_an_acknowledged_remainder() {
    let line = after_corrections(&[
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: vec!["grp-93".to_string()],
        },
    ]);
    assert_eq!(line.assigned_group_ids, vec!["grp-93".to_string()]);
    assert!(!line.remainder_acknowledged);
}

#[test]
fn bas_066b_marking_the_label_rejected_ends_the_hold() {
    let line = after_corrections(&[
        unassign(),
        BankStatementCorrection::LinkFund {
            bank_label: "CPAM93".to_string(),
            assignment: FundAssignment::Rejected,
        },
        link("CPAM93", "fund-93"),
    ]);
    assert_eq!(line.assigned_group_ids, vec!["grp-93".to_string()]);
}

#[test]
fn bas_064_without_the_unassign_the_auto_match_is_back() {
    let line = after_corrections(&[link("MGEN", "fund-mgen")]);
    assert_eq!(line.assigned_group_ids, vec!["grp-93".to_string()]);
}

// BAS-052 — when two lines compete for the same group, the OLDEST line
// (by bank date, not document order) wins the auto-match.
#[test]
fn auto_match_gives_conflicting_group_to_oldest_line() {
    let mappings = vec![BankFundLabelMapping {
        id: "map-1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-93".to_string()),
    }];
    let funds = vec![fund("fund-93", "93", "CPAM Seine-Saint-Denis")];
    // Document order puts the NEWER line first — sorting must still give
    // the group to the older 2026-01-16 line.
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-20".to_string(),
                label: "CPAM93".to_string(),
                amount: 100_000,
            },
            BankStatementCreditLine {
                date: "2026-01-16".to_string(),
                label: "CPAM93".to_string(),
                amount: 100_000,
            },
        ],
        total_credits: 200_000,
        unparsed_count: 0,
    };
    // In-window for both lines (D+2 and D+6).
    let groups = vec![group("grp-1", "fund-93", "2026-01-14", 100_000)];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(&parse_result, &repos, &[]).unwrap();
    // lines stay in document order: index 0 = 2026-01-20, index 1 = 2026-01-16.
    assert_eq!(
        recon.lines[1].assigned_group_ids,
        vec!["grp-1".to_string()],
        "the oldest line wins the conflicting group (BAS-052)"
    );
    assert_eq!(recon.lines[1].status, BankStatementLineStatus::Matched);
    assert!(recon.lines[0].assigned_group_ids.is_empty());
}

// BAS-068 — a partially-assigned line's candidate lists include its own
// assigned group and other groups filtered against the FULL line amount,
// so the hosts can recompose the assignment (seeded selection).
#[test]
fn partial_line_candidates_support_recomposition() {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let mappings = vec![BankFundLabelMapping {
        id: "map-1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-93".to_string()),
    }];
    let groups = vec![
        group("grp-60", "fund-93", "2026-01-12", 60_000),
        group("grp-40", "fund-93", "2026-01-13", 40_000),
    ];
    let funds = vec![fund("fund-93", "93", "CPAM Seine-Saint-Denis")];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["grp-60".to_string()],
    }];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert_eq!(line.status, BankStatementLineStatus::Partial);
    let ids: Vec<&str> = line
        .candidate_groups
        .iter()
        .map(|c| c.group_id.as_str())
        .collect();
    assert!(ids.contains(&"grp-60"), "own assigned group is a candidate");
    assert!(
        ids.contains(&"grp-40"),
        "other group qualifies against the full line amount"
    );
    // BAS-068 — most recent payment first (grp-40 is 01-13, grp-60 is 01-12).
    assert_eq!(ids, vec!["grp-40", "grp-60"]);
}

// BAS-068 / BAS-090 (owner, 2026-11-15) — no group of another fund is
// proposed to a line.
#[test]
fn candidates_exclude_a_group_of_another_fund() {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let mappings = vec![BankFundLabelMapping {
        id: "map-1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-93".to_string()),
    }];
    let groups = vec![group("grp-75", "fund-75", "2026-01-15", 100_000)];
    let funds = vec![
        fund("fund-93", "93", "CPAM Seine-Saint-Denis"),
        fund("fund-75", "75", "CPAM Paris"),
    ];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(&parse_result, &repos, &[]).unwrap();
    assert!(recon.lines[0].candidate_groups.is_empty());
}

// =========================================================================
// Bank-born groups (BAS-110–117) — AssignProcedures correction, D1/D2 open
// procedure candidates, group/procedure mutual exclusion, BAS-066 drop.
//
// `BankStatementReconciliationRepos.open_procedures` is a
// `HashMap<fund_id, Vec<OpenProcedureCandidate>>` — the orchestrator reads
// one page per known fund via `ProcedureRepository::find_open_by_fund_with_patient`
// (D2) and passes the aggregate in, mirroring how `funds`/`groups` are
// supplied in full and filtered inside the engine. `OpenProcedureCandidate`
// (procedure id, date, billed amount, patient name) is the sibling read
// model of `UnreconciledProcedure` pinned by plan decision D2.
// =========================================================================

fn open_procedure(
    id: &str,
    date: &str,
    billed: i64,
    patient_name: &str,
) -> crate::context::procedure::OpenProcedureCandidate {
    crate::context::procedure::OpenProcedureCandidate {
        procedure_id: id.to_string(),
        procedure_date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
        billed_amount: billed,
        patient_name: Some(patient_name.to_string()),
    }
}

fn one_fund_open_procedures(
    fund_id: &str,
    procs: Vec<crate::context::procedure::OpenProcedureCandidate>,
) -> HashMap<String, Vec<crate::context::procedure::OpenProcedureCandidate>> {
    HashMap::from([(fund_id.to_string(), procs)])
}

// BAS-112 — an unlinked (NeedsLink) line must not surface procedure
// candidates: they are scoped to the linked fund, which is not yet known.
#[test]
fn candidate_procedures_is_empty_while_needs_link() {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "UNKNOWN".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let funds = vec![fund("fund-1", "1", "CPAM Paris")];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let repos = BankStatementReconciliationRepos {
        mappings: &[],
        groups: &[],
        funds: &funds,
        open_procedures: &open_procedures,
    };

    let recon = compute_reconciliation(&parse_result, &repos, &[]).unwrap();
    let line = &recon.lines[0];
    assert_eq!(line.status, BankStatementLineStatus::NeedsLink);
    assert!(
        line.candidate_procedures.is_empty(),
        "an unlinked line must not surface procedure candidates (BAS-112)"
    );
}

// BAS-113 — assigning an open procedure whose billed amount exactly covers
// the line resolves it to Matched, mirroring the group-assignment path.
#[test]
fn assign_procedures_exact_amount_gives_matched() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM Seine-Saint-Denis")];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &[],
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![BankStatementCorrection::AssignProcedures {
        line_id: "line-0".to_string(),
        procedure_ids: vec!["proc-1".to_string()],
    }];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert_eq!(line.status, BankStatementLineStatus::Matched);
    assert_eq!(line.assigned_procedure_ids, vec!["proc-1".to_string()]);
    assert_eq!(line.covered_amount, 100_000);
}

// BAS-094/113 — the sum of assigned procedures' billed amounts may never
// exceed the line amount, exactly like group assignment.
#[test]
fn assign_procedures_overflow_returns_assignment_overflow() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            150_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &[],
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![BankStatementCorrection::AssignProcedures {
        line_id: "line-0".to_string(),
        procedure_ids: vec!["proc-1".to_string()],
    }];

    let result = compute_reconciliation(&parse_result, &repos, &corrections);
    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::AssignmentOverflow
            ))
        ),
        "billed amount exceeding the line amount must be rejected (BAS-094)"
    );
}

// BAS-113 — a procedure id that does not belong to the line's linked fund
// (or does not exist as an open candidate at all) is rejected with
// ProcedureNotEligible (subsumes unknown/not-open/wrong-fund).
#[test]
fn assign_procedures_wrong_fund_returns_procedure_not_eligible() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![
        fund("fund-1", "93", "CPAM 93"),
        fund("fund-2", "75", "CPAM Paris"),
    ];
    // proc-2 is an open procedure of fund-2, not the line's linked fund-1.
    let open_procedures = one_fund_open_procedures(
        "fund-2",
        vec![open_procedure(
            "proc-2",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &[],
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![BankStatementCorrection::AssignProcedures {
        line_id: "line-0".to_string(),
        procedure_ids: vec!["proc-2".to_string()],
    }];

    let result = compute_reconciliation(&parse_result, &repos, &corrections);
    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::ProcedureNotEligible
            ))
        ),
        "a procedure of a different fund (or unknown) must be rejected (BAS-113)"
    );
}

// BAS-113 — a procedure assigned to one line is consumed for every OTHER
// line's proposals (mirror of BAS-067), while remaining in its own line's
// list (the recomposition seed).
#[test]
fn assigned_procedure_vanishes_from_other_lines_candidate_procedures() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-shared",
            "2026-01-01",
            80_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-15".to_string(),
                label: "CPAM93".to_string(),
                amount: 80_000,
            },
            BankStatementCreditLine {
                date: "2026-01-16".to_string(),
                label: "CPAM93".to_string(),
                amount: 80_000,
            },
        ],
        total_credits: 160_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &[],
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![BankStatementCorrection::AssignProcedures {
        line_id: "line-0".to_string(),
        procedure_ids: vec!["proc-shared".to_string()],
    }];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    assert!(
        recon.lines[0]
            .candidate_procedures
            .iter()
            .any(|c| c.procedure_id == "proc-shared"),
        "the assigning line keeps its own procedure in the list (recomposition seed)"
    );
    assert!(
        !recon.lines[1]
            .candidate_procedures
            .iter()
            .any(|c| c.procedure_id == "proc-shared"),
        "a consumed procedure must vanish from every other line's proposals (BAS-113)"
    );
}

// BAS-113 — a procedure already consumed by another line cannot be
// reassigned, mirroring BAS-067 for groups.
#[test]
fn assign_procedures_already_consumed_returns_procedure_already_consumed() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-shared",
            "2026-01-01",
            80_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-15".to_string(),
                label: "CPAM93".to_string(),
                amount: 80_000,
            },
            BankStatementCreditLine {
                date: "2026-01-16".to_string(),
                label: "CPAM93".to_string(),
                amount: 80_000,
            },
        ],
        total_credits: 160_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &[],
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: vec!["proc-shared".to_string()],
        },
        BankStatementCorrection::AssignProcedures {
            line_id: "line-1".to_string(),
            procedure_ids: vec!["proc-shared".to_string()],
        },
    ];

    let result = compute_reconciliation(&parse_result, &repos, &corrections);
    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::ProcedureAlreadyConsumed
            ))
        ),
        "double-assigning the same procedure must yield ProcedureAlreadyConsumed (BAS-113)"
    );
}

// BAS-113 — group/procedure mutual exclusion, direction 1: assigning
// procedures after groups drops the group assignment (cascade, never an
// error) and releases the group back to the candidate pool.
#[test]
fn assign_procedures_after_groups_drops_the_group_assignment() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let groups = vec![group("group-a", "fund-1", "2026-01-10", 100_000)];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: vec!["group-a".to_string()],
        },
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: vec!["proc-1".to_string()],
        },
    ];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert!(
        line.assigned_group_ids.is_empty(),
        "AssignProcedures must supersede a prior AssignGroups on the same line (BAS-113)"
    );
    assert_eq!(line.assigned_procedure_ids, vec!["proc-1".to_string()]);
    assert!(
            line.candidate_groups.iter().any(|c| c.group_id == "group-a"),
            "the superseded group must be released back to the candidate pool, not stranded as consumed"
        );
}

// BAS-113 — group/procedure mutual exclusion, direction 2: assigning
// groups after procedures drops the procedure assignment.
#[test]
fn assign_groups_after_procedures_drops_the_procedure_assignment() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let groups = vec![group("group-a", "fund-1", "2026-01-10", 100_000)];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: vec!["proc-1".to_string()],
        },
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: vec!["group-a".to_string()],
        },
    ];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert!(
        line.assigned_procedure_ids.is_empty(),
        "AssignGroups must supersede a prior AssignProcedures on the same line (BAS-113)"
    );
    assert_eq!(line.assigned_group_ids, vec!["group-a".to_string()]);
    assert!(
            line.candidate_procedures
                .iter()
                .any(|c| c.procedure_id == "proc-1"),
            "the superseded procedure must be released back to the candidate pool, not stranded as consumed"
        );
}

// BAS-064/113 — the draft is a pure function of the correction list: the
// list without the correction that caused an exclusion cascade gives back
// the pre-exclusion state (here: the original auto-match).
#[test]
fn without_the_exclusion_the_auto_match_comes_back() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    // Exact fund + exact amount + same date as the credit line → auto-matches.
    let groups = vec![group("group-auto", "fund-1", "2026-01-15", 100_000)];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: &open_procedures,
    };

    let before = compute_reconciliation(&parse_result, &repos, &[]).unwrap();
    assert_eq!(before.lines[0].status, BankStatementLineStatus::Matched);
    assert_eq!(
        before.lines[0].assigned_group_ids,
        vec!["group-auto".to_string()]
    );

    let corrections = vec![BankStatementCorrection::AssignProcedures {
        line_id: "line-0".to_string(),
        procedure_ids: vec!["proc-1".to_string()],
    }];
    let with_procedure = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    assert!(with_procedure.lines[0].assigned_group_ids.is_empty());

    // Without the correction, recompute.
    let recomputed = compute_reconciliation(&parse_result, &repos, &[]).unwrap();
    assert_eq!(
        recomputed.lines[0].assigned_group_ids, before.lines[0].assigned_group_ids,
        "without the correction, the auto-match is back (BAS-064/113)"
    );
    assert_eq!(recomputed.lines[0].status, BankStatementLineStatus::Matched);
}

// BAS-066 amendment — re-linking a label to a different fund drops any
// procedure assignment made under the old fund (it would otherwise become
// wrong-fund ineligible under the new link).
#[test]
fn relink_label_to_different_fund_drops_assigned_procedures() {
    let funds = vec![
        fund("fund-a", "93", "CPAM 93"),
        fund("fund-b", "75", "CPAM Paris"),
    ];
    let open_procedures = one_fund_open_procedures(
        "fund-a",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &[],
        groups: &[],
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![
        BankStatementCorrection::LinkFund {
            bank_label: "CPAM93".to_string(),
            assignment: FundAssignment::Fund {
                fund_id: "fund-a".to_string(),
            },
        },
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: vec!["proc-1".to_string()],
        },
        BankStatementCorrection::LinkFund {
            bank_label: "CPAM93".to_string(),
            assignment: FundAssignment::Fund {
                fund_id: "fund-b".to_string(),
            },
        },
    ];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert_eq!(line.fund_id.as_deref(), Some("fund-b"));
    assert!(
        line.assigned_procedure_ids.is_empty(),
        "re-linking to a different fund must drop stale procedure assignments (BAS-066 amendment)"
    );
}

// BAS-117 — a credit smaller than every open procedure of the linked fund
// is an accepted dead-end: no combination can ever settle it without
// overflowing, and BAS-114 (auto-select) was not retained.
#[test]
fn credit_smaller_than_every_open_procedure_stays_needs_correction() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![
            open_procedure("proc-1", "2026-01-01", 60_000, "Jean Dupont"),
            open_procedure("proc-2", "2026-01-02", 80_000, "Marie Curie"),
        ],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 50_000,
        }],
        total_credits: 50_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &[],
        funds: &funds,
        open_procedures: &open_procedures,
    };

    let recon = compute_reconciliation(&parse_result, &repos, &[]).unwrap();
    assert_ne!(
        recon.lines[0].status,
        BankStatementLineStatus::Matched,
        "no auto-select of procedures (BAS-114 not retained)"
    );

    // Even the cheapest open procedure exceeds the line amount.
    let corrections = vec![BankStatementCorrection::AssignProcedures {
        line_id: "line-0".to_string(),
        procedure_ids: vec!["proc-1".to_string()],
    }];
    let result = compute_reconciliation(&parse_result, &repos, &corrections);
    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::AssignmentOverflow
            ))
        ),
        "a credit smaller than every open procedure is an accepted dead-end (BAS-117)"
    );
}

// BAS-113 — applying a new assignment (either kind) resets a previously
// acknowledged remainder, since its implied uncovered size changed.
#[test]
fn assign_procedures_resets_previously_acknowledged_remainder() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let groups = vec![group("group-a", "fund-1", "2026-01-10", 60_000)];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            40_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: vec!["group-a".to_string()],
        },
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: vec!["proc-1".to_string()],
        },
    ];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert!(
        !line.remainder_acknowledged,
        "a new assignment of either kind resets a previously acknowledged remainder (BAS-113)"
    );
    assert_eq!(line.status, BankStatementLineStatus::Partial);
}

// BAS-092/113 — the « Rapprocher avec reliquat » composition posts the
// assignment immediately followed by the acknowledgment: an
// AcknowledgeRemainder placed AFTER the line's last assignment survives
// the BAS-113 cascade and resolves the line. (The cascade only removes an
// acknowledgment that PRECEDES a later assignment — see
// assign_procedures_resets_previously_acknowledged_remainder.)
#[test]
fn acknowledge_after_procedure_assignment_survives_and_resolves_the_line() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let groups = vec![group("group-a", "fund-1", "2026-01-10", 60_000)];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            40_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: &open_procedures,
    };

    let corrections = vec![
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: vec!["proc-1".to_string()],
        },
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
    ];
    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert!(
        line.remainder_acknowledged,
        "an acknowledgment after the line's last assignment must stick (BAS-092)"
    );
    assert_eq!(
        line.status,
        BankStatementLineStatus::Matched,
        "assignment + acknowledged remainder resolves the line (BAS-092/113)"
    );
    assert_eq!(line.covered_amount, 40_000);
}

// =========================================================================
// BAS-123B — zero-item acknowledgment resolves (engine amendment).
// Amended BAS-061 status set: "matched ... or left aside — fund known,
// zero items, remainder acknowledged (BAS-123B)"; the needs-group bullet
// is amended to require "no acknowledged remainder". Defensive invariant:
// an acknowledgment never resolves a line whose label is unlinked.
// =========================================================================

// BAS-123B — a linked line with zero assigned settlement items and an
// acknowledged remainder resolves to Matched, even when both a candidate
// group AND a candidate open procedure exist — the acknowledgment (the
// user's explicit "leave aside" decision, BAS-123A) overrides the
// needs-group default.
#[test]
fn zero_items_acknowledged_remainder_resolves_matched_even_with_candidates() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    // A candidate group exists (amount 50_000 != line amount, so it does
    // NOT auto-match) — the line must still resolve once the remainder
    // is acknowledged, per BAS-123B ("even when candidates exist").
    let groups = vec![group("group-a", "fund-1", "2026-01-15", 50_000)];
    let open_procedures = one_fund_open_procedures(
        "fund-1",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            30_000,
            "Jean Dupont",
        )],
    );
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: &open_procedures,
    };
    let corrections = vec![BankStatementCorrection::AcknowledgeRemainder {
        line_id: "line-0".to_string(),
    }];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    // Sanity: candidates of both kinds really are present, so a Matched
    // outcome proves the acknowledgment — not an absence of candidates —
    // resolved the line.
    assert!(
        !line.candidate_groups.is_empty(),
        "a group candidate must exist for this to be a meaningful assertion"
    );
    assert!(
        !line.candidate_procedures.is_empty(),
        "a procedure candidate must exist for this to be a meaningful assertion"
    );
    assert!(line.assigned_group_ids.is_empty());
    assert!(line.assigned_procedure_ids.is_empty());
    assert_eq!(
            line.status,
            BankStatementLineStatus::Matched,
            "zero items + acknowledged remainder resolves the line even when candidates exist (BAS-123B)"
        );
    assert_eq!(
        line.covered_amount, 0,
        "the acknowledged remainder is never folded into covered_amount (BAS-091)"
    );
    assert!(line.remainder_acknowledged);
}

// BAS-123A/123B — the dialog's « Laisser de côté » composition: an
// assignment correction with an EMPTY selection, immediately followed by
// AcknowledgeRemainder, resolves the line to Matched (the zero-item form
// of the gold-action composition, BAS-113A).
#[test]
fn empty_assign_groups_then_acknowledge_remainder_resolves_matched() {
    let mappings = vec![BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    }];
    let funds = vec![fund("fund-1", "93", "CPAM 93")];
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &[],
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let corrections = vec![
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: Vec::new(),
        },
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
    ];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert_eq!(
            line.status,
            BankStatementLineStatus::Matched,
            "the leave-aside composition [empty AssignGroups, AcknowledgeRemainder] resolves the line (BAS-123A/BAS-123B)"
        );
    assert_eq!(line.covered_amount, 0);
    assert!(line.remainder_acknowledged);
}

// BAS-123B defensive invariant — an acknowledgment never resolves a line
// whose label is unlinked: NeedsLink must win over any acknowledged
// remainder (unreachable from screen 2, but must not silently resolve if
// it ever occurs on the raw wire).
#[test]
fn acknowledge_remainder_on_unlinked_line_stays_needs_link() {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "UNKNOWN".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let funds = vec![fund("fund-1", "1", "CPAM Paris")];
    let repos = BankStatementReconciliationRepos {
        mappings: &[],
        groups: &[],
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let corrections = vec![BankStatementCorrection::AcknowledgeRemainder {
        line_id: "line-0".to_string(),
    }];

    let recon = compute_reconciliation(&parse_result, &repos, &corrections).unwrap();
    let line = &recon.lines[0];
    assert_eq!(
            line.status,
            BankStatementLineStatus::NeedsLink,
            "an acknowledgment must never resolve a line whose label is unlinked (BAS-123B defensive invariant)"
        );
    assert!(
        line.remainder_acknowledged,
        "the acknowledgment itself still applies — the guard is status-only"
    );
}

// =========================================================================
// #695 — the four steps (#692): a changed link starts its lines again,
// no cross-fund match, the engine trims its own corrections, the recap.
// =========================================================================

fn line_on(date: &str, label: &str, amount: i64) -> BankStatementCreditLine {
    BankStatementCreditLine {
        date: date.to_string(),
        label: label.to_string(),
        amount,
    }
}

fn statement(lines: Vec<BankStatementCreditLine>) -> BankStatementParseResult {
    let total_credits = lines.iter().map(|l| l.amount).sum();
    BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: lines,
        total_credits,
        unparsed_count: 0,
    }
}

fn mapping(label: &str, fund_id: Option<&str>) -> BankFundLabelMapping {
    BankFundLabelMapping {
        id: format!("map-{label}"),
        bank_account_id: "acc-1".to_string(),
        bank_label: label.to_string(),
        fund_id: fund_id.map(str::to_string),
    }
}

fn assign_groups(line_id: &str, group_ids: &[&str]) -> BankStatementCorrection {
    BankStatementCorrection::AssignGroups {
        line_id: line_id.to_string(),
        group_ids: group_ids.iter().map(|g| g.to_string()).collect(),
    }
}

fn acknowledge(line_id: &str) -> BankStatementCorrection {
    BankStatementCorrection::AcknowledgeRemainder {
        line_id: line_id.to_string(),
    }
}

// BAS-090 (owner, 2026-11-15) — a group of another fund is refused, and the
// draft is unchanged.
#[test]
fn bas_090a_group_of_another_fund_is_refused() {
    let parse_result = statement(vec![line_on("2026-01-15", "CPAM93", 100_000)]);
    let mappings = vec![mapping("CPAM93", Some("fund-93"))];
    let groups = vec![group("grp-75", "fund-75", "2026-01-15", 100_000)];
    let funds = vec![
        fund("fund-93", "93", "CPAM 93"),
        fund("fund-75", "75", "CPAM Paris"),
    ];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let err = compute_reconciliation(
        &parse_result,
        &repos,
        &[assign_groups("line-0", &["grp-75"])],
    )
    .expect_err("a group of another fund must be refused");
    assert!(matches!(
        err,
        BankStatementReconciliationError::Task(BankStatementReconciliationTask::GroupNotEligible)
    ));
}

// BAS-066 (owner, 2026-11-15) — linking a label to a different fund drops
// the lines' assigned groups, returns them to the pool and re-runs the
// auto-match under the new fund.
#[test]
fn bas_066b_relink_to_another_fund_drops_assigned_groups() {
    let parse_result = statement(vec![line_on("2026-01-15", "VIR MUT", 100_000)]);
    let mappings = vec![mapping("VIR MUT", Some("fund-a"))];
    let groups = vec![
        group("grp-a", "fund-a", "2026-01-10", 60_000),
        group("grp-b", "fund-b", "2026-01-14", 100_000),
    ];
    let funds = vec![
        fund("fund-a", "1", "Mutuelle A"),
        fund("fund-b", "2", "Mutuelle B"),
    ];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-0", &["grp-a"]),
            link("VIR MUT", "fund-b"),
        ],
    )
    .expect("a changed link is never refused for what it drops");
    let line = &recon.lines[0];
    assert_eq!(line.fund_id.as_deref(), Some("fund-b"));
    assert_eq!(
        line.assigned_group_ids,
        vec!["grp-b".to_string()],
        "auto-match under the new fund"
    );
    assert_eq!(line.status, BankStatementLineStatus::Matched);
}

// BAS-066 / BAS-062A — a changed link ends the hold of a left-aside line:
// its empty assignment and its acknowledgment are dropped.
#[test]
fn bas_066b_relink_drops_left_aside_and_ends_the_hold() {
    let parse_result = statement(vec![line_on("2026-01-15", "VIR MUT", 100_000)]);
    let mappings = vec![mapping("VIR MUT", Some("fund-a"))];
    let groups = vec![group("grp-b", "fund-b", "2026-01-14", 100_000)];
    let funds = vec![
        fund("fund-a", "1", "Mutuelle A"),
        fund("fund-b", "2", "Mutuelle B"),
    ];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-0", &[]),
            acknowledge("line-0"),
            link("VIR MUT", "fund-b"),
        ],
    )
    .unwrap();
    let line = &recon.lines[0];
    assert!(
        !line.remainder_acknowledged,
        "the acknowledgment is dropped"
    );
    assert_eq!(
        line.assigned_group_ids,
        vec!["grp-b".to_string()],
        "the hold ended"
    );
}

// BAS-066C — linking a label to the fund it already has drops nothing.
#[test]
fn bas_066c_link_to_the_same_fund_keeps_the_settlement() {
    let parse_result = statement(vec![line_on("2026-01-15", "VIR MUT", 100_000)]);
    let mappings = vec![mapping("VIR MUT", Some("fund-a"))];
    let groups = vec![group("grp-a", "fund-a", "2026-01-10", 60_000)];
    let funds = vec![fund("fund-a", "1", "Mutuelle A")];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-0", &["grp-a"]),
            acknowledge("line-0"),
            link("VIR MUT", "fund-a"),
        ],
    )
    .unwrap();
    let line = &recon.lines[0];
    assert_eq!(line.assigned_group_ids, vec!["grp-a".to_string()]);
    assert!(line.remainder_acknowledged);
    assert_eq!(line.status, BankStatementLineStatus::Matched);
}

// #632 — after any link, the auto-match is re-attempted on every free line, whatever
// its label: linking X frees nothing on X's held line, and Y's line, missed while the
// group was taken, gets it.
#[test]
fn bas_066a_a_link_auto_matches_a_free_line_of_another_label() {
    let parse_result = statement(vec![
        line_on("2026-01-15", "VIR X", 100_000),
        line_on("2026-01-16", "VIR Y", 100_000),
    ]);
    let mappings = vec![
        mapping("VIR X", Some("fund-a")),
        mapping("VIR Y", Some("fund-a")),
    ];
    let groups = vec![group("grp-a", "fund-a", "2026-01-10", 100_000)];
    let funds = vec![fund("fund-a", "1", "Mutuelle A")];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[assign_groups("line-0", &[]), link("VIR X", "fund-a")],
    )
    .unwrap();

    assert!(
        recon.lines[0].assigned_group_ids.is_empty(),
        "line-0 is held empty (BAS-062A)"
    );
    assert_eq!(recon.lines[1].assigned_group_ids, vec!["grp-a".to_string()]);
    assert_eq!(recon.lines[1].status, BankStatementLineStatus::Matched);
}

// BAS-066C — marking a rejected label rejected again drops nothing: its line stays
// rejected and the other labels keep their settlement.
#[test]
fn bas_066c_rejecting_a_rejected_label_again_drops_nothing() {
    let parse_result = statement(vec![
        line_on("2026-01-15", "VIR MUT", 100_000),
        line_on("2026-01-16", "LOYER", 75_000),
    ]);
    let mappings = vec![mapping("VIR MUT", Some("fund-a")), mapping("LOYER", None)];
    let groups = vec![group("grp-a", "fund-a", "2026-01-10", 100_000)];
    let funds = vec![fund("fund-a", "1", "Mutuelle A")];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let reject_again = BankStatementCorrection::LinkFund {
        bank_label: "LOYER".to_string(),
        assignment: FundAssignment::Rejected,
    };

    let recon = compute_reconciliation(&parse_result, &repos, &[reject_again]).unwrap();

    assert_eq!(recon.lines[0].assigned_group_ids, vec!["grp-a".to_string()]);
    assert_eq!(recon.lines[0].status, BankStatementLineStatus::Matched);
    assert_eq!(recon.lines[1].status, BankStatementLineStatus::Rejected);
}

// BAS-066C — a rejected line rejected again keeps its acknowledgment.
#[test]
fn bas_066c_rejecting_again_keeps_the_acknowledgment() {
    let parse_result = statement(vec![line_on("2026-01-16", "LOYER", 75_000)]);
    let mappings = vec![mapping("LOYER", None)];
    let funds = vec![fund("fund-a", "1", "Mutuelle A")];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &[],
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let reject = || BankStatementCorrection::LinkFund {
        bank_label: "LOYER".to_string(),
        assignment: FundAssignment::Rejected,
    };

    let recon =
        compute_reconciliation(&parse_result, &repos, &[acknowledge("line-0"), reject()]).unwrap();

    assert!(recon.lines[0].remainder_acknowledged);
    assert_eq!(recon.lines[0].status, BankStatementLineStatus::Rejected);
}

// BAS-066 — the other labels' lines keep their settlement.
#[test]
fn bas_066b_relink_leaves_other_labels_alone() {
    let parse_result = statement(vec![
        line_on("2026-01-15", "VIR MUT", 100_000),
        line_on("2026-01-16", "CPAM93", 50_000),
    ]);
    let mappings = vec![
        mapping("VIR MUT", Some("fund-a")),
        mapping("CPAM93", Some("fund-93")),
    ];
    let groups = vec![
        group("grp-a", "fund-a", "2026-01-10", 60_000),
        group("grp-93", "fund-93", "2026-01-01", 30_000),
    ];
    let funds = vec![
        fund("fund-a", "1", "Mutuelle A"),
        fund("fund-b", "2", "Mutuelle B"),
        fund("fund-93", "93", "CPAM 93"),
    ];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-0", &["grp-a"]),
            assign_groups("line-1", &["grp-93"]),
            link("VIR MUT", "fund-b"),
        ],
    )
    .unwrap();
    assert!(recon.lines[0].assigned_group_ids.is_empty());
    assert_eq!(
        recon.lines[1].assigned_group_ids,
        vec!["grp-93".to_string()]
    );
}

// BAS-064A — a correction dropped by a changed link never comes back, even
// when the label is linked back to its first fund.
#[test]
fn bas_064a_dropped_correction_never_comes_back() {
    let parse_result = statement(vec![line_on("2026-01-15", "VIR MUT", 100_000)]);
    let mappings = vec![mapping("VIR MUT", Some("fund-a"))];
    let groups = vec![group("grp-a", "fund-a", "2026-01-10", 60_000)];
    let funds = vec![
        fund("fund-a", "1", "Mutuelle A"),
        fund("fund-b", "2", "Mutuelle B"),
    ];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-0", &["grp-a"]),
            link("VIR MUT", "fund-b"),
            link("VIR MUT", "fund-a"),
        ],
    )
    .unwrap();
    let line = &recon.lines[0];
    assert!(
        line.assigned_group_ids.is_empty(),
        "the dropped assignment stays dropped"
    );
    assert_eq!(line.status, BankStatementLineStatus::NeedsGroup);
}

// BAS-066B / BAS-066 — marking the label rejected drops the settlement;
// a later link of that label re-attempts the auto-match.
#[test]
fn bas_066b_rejection_then_link_reattempts_the_auto_match() {
    let parse_result = statement(vec![line_on("2026-01-15", "VIR MUT", 100_000)]);
    let mappings = vec![mapping("VIR MUT", Some("fund-a"))];
    let groups = vec![
        group("grp-a", "fund-a", "2026-01-10", 60_000),
        group("grp-a2", "fund-a", "2026-01-14", 100_000),
    ];
    let funds = vec![fund("fund-a", "1", "Mutuelle A")];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-0", &["grp-a"]),
            BankStatementCorrection::LinkFund {
                bank_label: "VIR MUT".to_string(),
                assignment: FundAssignment::Rejected,
            },
            link("VIR MUT", "fund-a"),
        ],
    )
    .unwrap();
    assert_eq!(
        recon.lines[0].assigned_group_ids,
        vec!["grp-a2".to_string()]
    );
}

// The recap (#695): the matched lines with a settlement item, their full
// amount, and the lines partly paid. A left-aside line and a rejected one
// are not counted.
#[test]
fn test_recap_counts_each_kind_of_line() {
    let parse_result = statement(vec![
        line_on("2026-01-15", "CPAM93", 100_000), // auto-matched
        line_on("2026-01-16", "CPAM93", 80_000),  // partly paid
        line_on("2026-01-17", "CPAM93", 20_000),  // left aside
        line_on("2026-01-18", "LOYER", 75_000),   // rejected
    ]);
    let mappings = vec![mapping("CPAM93", Some("fund-93")), mapping("LOYER", None)];
    let groups = vec![
        group("grp-full", "fund-93", "2026-01-14", 100_000),
        group("grp-part", "fund-93", "2026-01-02", 50_000),
    ];
    let funds = vec![fund("fund-93", "93", "CPAM 93")];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-1", &["grp-part"]),
            acknowledge("line-1"),
            assign_groups("line-2", &[]),
            acknowledge("line-2"),
        ],
    )
    .unwrap();
    let recap = &recon.recap;
    assert_eq!(recap.lines_taken_count, 2);
    assert_eq!(
        recap.total_amount, 180_000,
        "the full amounts, remainder included"
    );
    assert_eq!(recap.partly_paid_lines.len(), 1);
    let partly = &recap.partly_paid_lines[0];
    assert_eq!(partly.line_id, "line-1");
    assert_eq!(partly.credit_line.amount, 80_000);
    assert_eq!(partly.covered_amount, 50_000);
    assert_eq!(partly.remainder_amount, 30_000);
    assert_eq!(partly.fund_id, "fund-93");
}

// BAS-066B (spec check, #695) — a changed link is never refused for what
// it drops: an unassign on its line, then that group taken by another
// line, then the label linked to another fund.
#[test]
fn bas_066b_changed_link_after_the_group_moved_is_not_refused() {
    let parse_result = statement(vec![
        line_on("2026-01-15", "X", 100_000),
        line_on("2026-03-01", "Y", 100_000),
    ]);
    let mappings = vec![mapping("X", Some("fund-a")), mapping("Y", Some("fund-a"))];
    let groups = vec![group("grp-a", "fund-a", "2026-01-15", 100_000)];
    let funds = vec![
        fund("fund-a", "1", "Mutuelle A"),
        fund("fund-b", "2", "Mutuelle B"),
    ];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-0", &[]),
            assign_groups("line-1", &["grp-a"]),
            link("X", "fund-b"),
        ],
    )
    .expect("a changed link is never refused for what it drops");
    assert_eq!(recon.lines[0].fund_id.as_deref(), Some("fund-b"));
    assert_eq!(recon.lines[1].assigned_group_ids, vec!["grp-a".to_string()]);
}

// BAS-113 / BAS-064A (spec check, #695) — an assignment of one kind that
// replaces the other is never refused: the auto-matched group released by
// a procedure assignment, taken by another line, then the first line
// assigned another group.
#[test]
fn bas_113_replacing_assignment_after_the_group_moved_is_not_refused() {
    let parse_result = statement(vec![
        line_on("2026-01-15", "X", 100_000),
        line_on("2026-03-01", "Y", 100_000),
    ]);
    let mappings = vec![mapping("X", Some("fund-a")), mapping("Y", Some("fund-a"))];
    let groups = vec![
        group("grp-a", "fund-a", "2026-01-15", 100_000),
        group("grp-c", "fund-a", "2026-01-02", 40_000),
    ];
    let funds = vec![fund("fund-a", "1", "Mutuelle A")];
    let open_procedures = one_fund_open_procedures(
        "fund-a",
        vec![open_procedure(
            "proc-1",
            "2026-01-01",
            100_000,
            "Jean Dupont",
        )],
    );
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: &open_procedures,
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            BankStatementCorrection::AssignProcedures {
                line_id: "line-0".to_string(),
                procedure_ids: vec!["proc-1".to_string()],
            },
            assign_groups("line-1", &["grp-a"]),
            assign_groups("line-0", &["grp-c"]),
        ],
    )
    .expect("a replacing assignment is never refused for what it replaces");
    assert_eq!(recon.lines[0].assigned_group_ids, vec!["grp-c".to_string()]);
    assert!(recon.lines[0].assigned_procedure_ids.is_empty());
    assert_eq!(recon.lines[1].assigned_group_ids, vec!["grp-a".to_string()]);
}

// BAS-067 / BAS-066B — a group released by a changed link can be assigned
// to another line.
#[test]
fn bas_067_group_released_by_a_changed_link_goes_to_another_line() {
    let parse_result = statement(vec![
        line_on("2026-01-15", "X", 100_000),
        line_on("2026-03-01", "Y", 100_000),
    ]);
    let mappings = vec![mapping("X", Some("fund-a")), mapping("Y", Some("fund-a"))];
    let groups = vec![group("grp-a", "fund-a", "2026-01-15", 100_000)];
    let funds = vec![
        fund("fund-a", "1", "Mutuelle A"),
        fund("fund-b", "2", "Mutuelle B"),
    ];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[link("X", "fund-b"), assign_groups("line-1", &["grp-a"])],
    )
    .expect("the released group is free for another line");
    assert!(recon.lines[0].assigned_group_ids.is_empty());
    assert_eq!(recon.lines[1].assigned_group_ids, vec!["grp-a".to_string()]);
}

// BAS-066B — a first link of a label that had no fund counts as a change:
// an empty assignment and an acknowledgment made while it was unlinked are
// dropped, and the auto-match runs.
#[test]
fn bas_066b_first_link_of_an_unassigned_label_starts_its_lines() {
    let parse_result = statement(vec![line_on("2026-01-15", "NEW", 100_000)]);
    let groups = vec![group("grp-a", "fund-a", "2026-01-14", 100_000)];
    let funds = vec![fund("fund-a", "1", "Mutuelle A")];
    let repos = BankStatementReconciliationRepos {
        mappings: &[],
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-0", &[]),
            acknowledge("line-0"),
            link("NEW", "fund-a"),
        ],
    )
    .unwrap();
    let line = &recon.lines[0];
    assert_eq!(line.assigned_group_ids, vec!["grp-a".to_string()]);
    assert!(!line.remainder_acknowledged);
}

// #697 — the recap carries the statement's period, and its month when the
// period covers exactly one calendar month.
fn recap_with_period(period: Option<&str>) -> BankStatementRecap {
    let funds = vec![fund("fund-93", "93", "CPAM 93")];
    let repos = BankStatementReconciliationRepos {
        mappings: &[],
        groups: &[],
        funds: &funds,
        open_procedures: no_open_procedures(),
    };
    let mut parse_result = statement(vec![line_on("2026-10-10", "CPAM93", 1_000)]);
    parse_result.period = period.map(str::to_string);
    compute_reconciliation(&parse_result, &repos, &[])
        .unwrap()
        .recap
}

#[test]
fn test_recap_period_of_one_whole_month_names_the_month() {
    let october = recap_with_period(Some("du 01/10/2026 au 31/10/2026"));
    assert_eq!(october.period_start.as_deref(), Some("2026-10-01"));
    assert_eq!(october.period_end.as_deref(), Some("2026-10-31"));
    assert_eq!(october.period_month.as_deref(), Some("2026-10"));
}

#[test]
fn test_recap_period_across_two_months_has_dates_but_no_month() {
    let straddling = recap_with_period(Some("du 15/09/2026 au 14/10/2026"));
    assert_eq!(straddling.period_start.as_deref(), Some("2026-09-15"));
    assert_eq!(straddling.period_end.as_deref(), Some("2026-10-14"));
    assert_eq!(straddling.period_month, None);
}

#[test]
fn test_recap_period_of_a_leap_february_names_the_month() {
    let february = recap_with_period(Some("du 01/02/2028 au 29/02/2028"));
    assert_eq!(february.period_month.as_deref(), Some("2028-02"));
}

#[test]
fn test_recap_without_a_period_has_no_dates() {
    let unknown = recap_with_period(None);
    assert_eq!(unknown.period_start, None);
    assert_eq!(unknown.period_end, None);
    assert_eq!(unknown.period_month, None);
}
