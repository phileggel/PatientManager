use super::super::test_support::{created, d, setup, written_off};
use crate::context::procedure::domain::{
    ExpectedPaymentMethod, PaymentMethod, ProcedureRepository, ProcedureStatus,
};

async fn seed_patient(pool: &sqlx::SqlitePool, id: &str, ssn: &str) {
    sqlx::query!(
        "INSERT INTO patient (id, is_anonymous, ssn) VALUES (?, 0, ?)",
        id,
        ssn
    )
    .execute(pool)
    .await
    .unwrap();
}

/// Seeds a patient row WITH a display name (unlike `seed_patient`, which
/// leaves `name` NULL) — needed to assert the patient-name JOIN.
async fn seed_named_patient(pool: &sqlx::SqlitePool, id: &str, name: &str) {
    sqlx::query!(
        "INSERT INTO patient (id, is_anonymous, name) VALUES (?, 0, ?)",
        id,
        name
    )
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn find_created_in_date_range_returns_matching() {
    let repo = setup().await;
    repo.create_procedure(
        "p1".to_string(),
        None,
        "t1".to_string(),
        d("2026-03-05"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    repo.create_procedure(
        "p2".to_string(),
        None,
        "t1".to_string(),
        d("2026-04-01"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    let result = repo
        .find_created_in_date_range(d("2026-03-01"), d("2026-03-31"))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].patient_id, "p1");
}

#[tokio::test]
async fn find_procedures_by_ssns_and_date_range_with_ssn_returns_ssn_field() {
    let repo = setup().await;
    seed_patient(&repo.pool, "patient-1", "333333333333").await;
    repo.create_procedure(
        "patient-1".into(),
        None,
        "t1".into(),
        d("2026-04-10"),
        3000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();

    let ssns = vec!["333333333333".to_string()];
    let result = repo
        .find_procedures_by_ssns_and_date_range_with_ssn(&ssns, d("2026-04-01"), d("2026-04-30"))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].0, "333333333333");
    assert_eq!(result[0].1.patient_id, "patient-1");
}

#[tokio::test]
async fn find_procedures_by_ssns_and_date_range_with_ssn_empty_returns_empty() {
    let repo = setup().await;
    let result = repo
        .find_procedures_by_ssns_and_date_range_with_ssn(&[], d("2026-01-01"), d("2026-12-31"))
        .await
        .unwrap();
    assert!(result.is_empty());
}

/// FPA-010 — the lines of a statement take only `Created` procedures.
#[tokio::test]
async fn fpa_010_only_the_created_procedures_are_read_for_a_statement() {
    let repo = setup().await;
    seed_patient(&repo.pool, "patient-1", "444444444444").await;
    for status in ProcedureStatus::ALL {
        repo.create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d("2026-04-10"),
            3000,
            PaymentMethod::None,
            None,
            None,
            None,
            status,
        )
        .await
        .unwrap();
    }

    let read = repo
        .find_procedures_by_ssns_and_date_range_with_ssn(
            &["444444444444".to_string()],
            d("2026-04-01"),
            d("2026-04-30"),
        )
        .await
        .unwrap();

    let statuses: Vec<ProcedureStatus> = read.iter().map(|(_, p)| p.payment_status).collect();
    assert_eq!(statuses, [ProcedureStatus::Created]);
}

#[tokio::test]
async fn find_created_by_fund_returns_created_with_fund() {
    let repo = setup().await;
    // Created with fund → should appear
    repo.create_procedure(
        "p1".into(),
        Some("fund-1".into()),
        "t1".into(),
        d("2026-01-10"),
        5000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    // Created without fund → should NOT appear
    repo.create_procedure(
        "p2".into(),
        None,
        "t1".into(),
        d("2026-01-11"),
        5000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();

    let result = repo.find_created_by_fund("fund-1").await.unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].patient_id, "p1");
}

#[tokio::test]
async fn find_unreconciled_by_date_range_returns_created_not_in_group() {
    let repo = setup().await;
    seed_patient(&repo.pool, "patient-1", "444444444444").await;
    let created = repo
        .create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d("2026-02-10"),
            1000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

    let result = repo
        .find_unreconciled_by_date_range(d("2026-02-01"), d("2026-02-28"))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].procedure_id, created.id);
    assert_eq!(result[0].patient_ssn, Some("444444444444".to_string()));
    assert_eq!(result[0].fund_id, None);
}

#[tokio::test]
async fn fpa_161_an_unreconciled_procedure_is_read_with_its_fund() {
    let repo = setup().await;
    seed_patient(&repo.pool, "patient-1", "444444444444").await;
    repo.create_procedure(
        "patient-1".into(),
        Some("fund-1".into()),
        "t1".into(),
        d("2026-02-10"),
        1000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();

    let result = repo
        .find_unreconciled_by_date_range(d("2026-02-01"), d("2026-02-28"))
        .await
        .unwrap();

    assert_eq!(result[0].fund_id.as_deref(), Some("fund-1"));
}

/// #365 — both reads take a `Created` procedure in no fund payment line; only the bank's leaves
/// out one billed at 0 (BAS-112).
#[tokio::test]
async fn test_365_a_procedure_held_by_a_line_or_not_created_is_in_neither_read() {
    let repo = setup().await;
    seed_patient(&repo.pool, "patient-1", "444444444444").await;
    let mut ids = Vec::new();
    for (billed, status) in [
        (50_000, ProcedureStatus::Created),
        (0, ProcedureStatus::Created),
        (50_000, ProcedureStatus::Reconciled),
        (50_000, ProcedureStatus::Created),
    ] {
        let stored = repo
            .create_procedure(
                "patient-1".into(),
                Some("fund-1".into()),
                "t1".into(),
                d("2026-02-10"),
                billed,
                PaymentMethod::None,
                None,
                None,
                None,
                status,
            )
            .await
            .unwrap();
        ids.push(stored.id);
    }
    let [open, free, _reconciled, held] = ids.as_slice() else {
        panic!("four procedures are stored");
    };
    sqlx::query(
        "INSERT INTO fund_payment_group (id, fund_id, payment_date, total_amount)
         VALUES ('group-1', 'fund-1', '2026-02-12', 50000)",
    )
    .execute(&repo.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id)
         VALUES ('line-1', 'group-1', ?)",
    )
    .bind(held)
    .execute(&repo.pool)
    .await
    .unwrap();

    let of_period = repo
        .find_unreconciled_by_date_range(d("2026-02-01"), d("2026-02-28"))
        .await
        .unwrap();
    let of_fund = repo.find_open_by_fund_with_patient("fund-1").await.unwrap();

    let listed: Vec<&str> = of_period.iter().map(|p| p.procedure_id.as_str()).collect();
    assert_eq!(listed, [open.as_str(), free.as_str()]);
    let offered: Vec<&str> = of_fund.iter().map(|p| p.procedure_id.as_str()).collect();
    assert_eq!(offered, [open.as_str()]);
}

#[tokio::test]
async fn fpa_500_fpa_161_a_written_off_procedure_is_read_flagged() {
    let repo = setup().await;
    seed_patient(&repo.pool, "patient-1", "444444444444").await;
    let written_off = written_off(&repo, "2026-09-10").await;
    let open = created(&repo, "2026-09-11").await;

    let read: Vec<(String, bool)> = repo
        .find_unreconciled_by_date_range(d("2026-09-01"), d("2026-09-30"))
        .await
        .unwrap()
        .into_iter()
        .map(|p| (p.procedure_id, p.written_off))
        .collect();

    // FPA-161 keeps it as a candidate (PRO-342A); the FPA-500 report drops it (FPA-500a).
    assert_eq!(read, vec![(written_off.id, true), (open.id, false)]);
}

#[tokio::test]
async fn find_created_by_fund_before_date_returns_matching() {
    let repo = setup().await;
    // Created with fund-1, within date range
    repo.create_procedure(
        "p1".into(),
        Some("fund-1".into()),
        "t1".into(),
        d("2026-01-10"),
        1000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    // Created with fund-1, after cutoff → should not appear
    repo.create_procedure(
        "p2".into(),
        Some("fund-1".into()),
        "t1".into(),
        d("2026-03-01"),
        2000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    // Created with different fund → should not appear
    repo.create_procedure(
        "p3".into(),
        Some("fund-2".into()),
        "t1".into(),
        d("2026-01-15"),
        3000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();

    let result = repo
        .find_created_by_fund_before_date("fund-1", d("2026-02-01"))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].patient_id, "p1");
}

// D1 — the predicate: fund_id matches, payment_status == CREATED,
// billed_amount > 0. Wrong fund, non-CREATED and zero-billed
// procedures are all excluded; the patient name resolves via the JOIN.
#[tokio::test]
async fn find_open_by_fund_with_patient_matches_the_d1_predicate() {
    let repo = setup().await;
    seed_named_patient(&repo.pool, "patient-1", "Jean Dupont").await;

    let eligible = repo
        .create_procedure(
            "patient-1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-10"),
            50_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

    // Wrong fund — excluded.
    repo.create_procedure(
        "patient-1".into(),
        Some("fund-2".into()),
        "t1".into(),
        d("2026-01-11"),
        50_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();

    // Not CREATED (already reconciled) — excluded.
    repo.create_procedure(
        "patient-1".into(),
        Some("fund-1".into()),
        "t1".into(),
        d("2026-01-12"),
        50_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Reconciled,
    )
    .await
    .unwrap();

    // Zero billed amount — excluded.
    repo.create_procedure(
        "patient-1".into(),
        Some("fund-1".into()),
        "t1".into(),
        d("2026-01-13"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();

    let result = repo.find_open_by_fund_with_patient("fund-1").await.unwrap();

    assert_eq!(
        result.len(),
        1,
        "only the fund-1/CREATED/billed>0 row qualifies (D1)"
    );
    assert_eq!(result[0].procedure_id, eligible.id);
    assert_eq!(result[0].billed_amount, 50_000);
    assert_eq!(result[0].patient_name, Some("Jean Dupont".to_string()));
}

// D1 anti-join — a CREATED procedure of the right fund with billed > 0 is
// still excluded once it belongs to a fund_payment_line: the
// anti-join is mandatory because group creation and the status flip are
// separate, non-atomic writes.
#[tokio::test]
async fn find_open_by_fund_with_patient_excludes_procedure_already_in_a_group_line() {
    let repo = setup().await;
    seed_named_patient(&repo.pool, "patient-1", "Jean Dupont").await;

    let grouped = repo
        .create_procedure(
            "patient-1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-10"),
            50_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

    sqlx::query!(
            "INSERT INTO fund_payment_group (id, fund_id, payment_date, total_amount) VALUES (?, ?, ?, ?)",
            "grp-1",
            "fund-1",
            "2026-01-05",
            50_000
        )
        .execute(&repo.pool)
        .await
        .unwrap();
    sqlx::query!(
        "INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id) VALUES (?, ?, ?)",
        "line-1",
        "grp-1",
        grouped.id
    )
    .execute(&repo.pool)
    .await
    .unwrap();

    let result = repo.find_open_by_fund_with_patient("fund-1").await.unwrap();

    assert!(
        result.is_empty(),
        "a procedure already referenced by a fund_payment_line must be excluded (D1 anti-join)"
    );
}

// BAS-112 — ordered oldest procedure_date first, id tiebreak on equal dates.
#[tokio::test]
async fn find_open_by_fund_with_patient_orders_oldest_first_with_id_tiebreak() {
    let repo = setup().await;
    seed_named_patient(&repo.pool, "patient-1", "Jean Dupont").await;

    let earliest = repo
        .create_procedure(
            "patient-1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-05"),
            10_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
    let same_date_a = repo
        .create_procedure(
            "patient-1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-10"),
            20_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
    let same_date_b = repo
        .create_procedure(
            "patient-1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-10"),
            30_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

    let mut same_date_ids = [same_date_a.id.clone(), same_date_b.id.clone()];
    same_date_ids.sort();

    let result = repo.find_open_by_fund_with_patient("fund-1").await.unwrap();
    let ids: Vec<String> = result.iter().map(|c| c.procedure_id.clone()).collect();

    assert_eq!(
        ids,
        vec![
            earliest.id.clone(),
            same_date_ids[0].clone(),
            same_date_ids[1].clone()
        ],
        "oldest procedure_date first; id ascending as the tiebreak (BAS-112)"
    );
}

/// FPM-100, BAS-112, FPA-101 — every read of the procedures a fund is to pay answers as the
/// domain does, whatever the method.
#[tokio::test]
async fn fpm_100_each_read_gives_the_procedures_the_domain_says_a_fund_is_to_pay() {
    let repo = setup().await;
    seed_patient(&repo.pool, "patient-1", "333333333333").await;
    let procedure = repo
        .create_procedure(
            "patient-1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-09-14"),
            60_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

    for method in ExpectedPaymentMethod::ALL {
        let procedure = procedure.clone().expecting(method);
        repo.update_procedure(procedure.clone()).await.unwrap();
        let ssns = ["333333333333".to_string()];
        let (from, to) = (d("2026-09-01"), d("2026-09-30"));

        let for_a_payment = repo.find_created_by_fund("fund-1").await.unwrap();
        let for_an_edit = repo
            .find_created_by_fund_before_date("fund-1", to)
            .await
            .unwrap();
        let for_a_wire = repo.find_open_by_fund_with_patient("fund-1").await.unwrap();
        let for_a_statement = repo
            .find_procedures_by_ssns_and_date_range_with_ssn(&ssns, from, to)
            .await
            .unwrap();

        let expected = usize::from(procedure.may_join_fund_payment());
        assert_eq!(for_a_payment.len(), expected, "{method:?}");
        assert_eq!(for_an_edit.len(), expected, "{method:?}");
        assert_eq!(for_a_wire.len(), expected, "{method:?}");
        assert_eq!(for_a_statement.len(), expected, "{method:?}");
    }
}
