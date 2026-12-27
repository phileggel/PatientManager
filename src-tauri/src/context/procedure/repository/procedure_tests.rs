use super::super::test_support::{created, d, setup, written_off};
use super::*;

fn make_procedure(
    patient_id: &str,
    procedure_type_id: &str,
    date: &str,
) -> anyhow::Result<Procedure> {
    Procedure::new(
        patient_id.to_string(),
        None,
        procedure_type_id.to_string(),
        d(date),
        10000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .map_err(Into::into)
}

async fn created_procedure(repo: &SqliteProcedureRepository) -> Procedure {
    repo.create_procedure(
        "p1".to_string(),
        None,
        "t1".to_string(),
        d("2026-01-01"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap()
}

async fn rows_with_id(repo: &SqliteProcedureRepository, id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM procedure WHERE id = ?")
        .bind(id)
        .fetch_one(&repo.pool)
        .await
        .unwrap()
}

async fn stored(repo: &SqliteProcedureRepository, id: &str) -> Procedure {
    repo.read_procedure(id).await.unwrap().expect("stored")
}

#[tokio::test]
async fn create_and_read_procedure() {
    let repo = setup().await;
    let p = make_procedure("patient-1", "type-1", "2026-01-15").unwrap();
    let created = repo
        .create_procedure(
            p.patient_id.clone(),
            p.fund_id.clone(),
            p.procedure_type_id.clone(),
            d("2026-01-15"),
            p.billed_amount,
            p.payment_method,
            None,
            None,
            p.paid_amount,
            p.payment_status,
        )
        .await
        .unwrap();

    let found = repo.read_procedure(&created.id).await.unwrap().unwrap();
    assert_eq!(found.patient_id, "patient-1");
}

#[tokio::test]
async fn read_procedure_returns_none_for_unknown_id() {
    let repo = setup().await;
    let found = repo.read_procedure("no-such-id").await.unwrap();
    assert!(found.is_none());
}

#[tokio::test]
async fn read_all_procedures_returns_created_records() {
    let repo = setup().await;
    repo.create_procedure(
        "p1".to_string(),
        None,
        "t1".to_string(),
        d("2026-01-01"),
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
        d("2026-01-02"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    let all = repo.read_all_procedures().await.unwrap();
    assert_eq!(all.len(), 2);
}

/// PRO-170 — the list's order within a day rests on it.
#[tokio::test]
async fn read_all_procedures_reads_a_day_in_the_order_it_was_recorded() {
    let repo = setup().await;
    let mut recorded = Vec::new();
    for _ in 0..6 {
        recorded.push(created_procedure(&repo).await.id);
    }

    let all = repo.read_all_procedures().await.unwrap();

    let read: Vec<String> = all.into_iter().map(|p| p.id).collect();
    assert_eq!(read, recorded);
}

/// PRO-030 — a delete removes the row itself, not a flag.
#[tokio::test]
async fn test_588_delete_procedure_really_deletes() {
    let repo = setup().await;
    let created = created_procedure(&repo).await;

    let deleted = repo.delete_procedure(&created.id).await.unwrap();

    assert!(deleted);
    assert_eq!(rows_with_id(&repo, &created.id).await, 0);
}

/// PRO-030 — a procedure a payment line, a bank link or a procedure refund still
/// refers to is not deleted, whatever its status.
#[tokio::test]
async fn test_588_delete_procedure_refused_while_referred_to() {
    for reference in [
            "INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id) VALUES ('ref', 'g', ?)",
            "INSERT INTO bank_transfer_procedure_link (id, bank_transfer_id, procedure_id) VALUES ('ref', 't', ?)",
            "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, previous_payment_status) VALUES ('ref', ?, 'other', 'g', 't', '2026-01-20', 'CREATED')",
            "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, previous_payment_status) VALUES ('ref', 'other', ?, 'g', 't', '2026-01-20', 'CREATED')",
        ] {
            let repo = setup().await;
            let created = created_procedure(&repo).await;
            sqlx::query(reference)
                .bind(&created.id)
                .execute(&repo.pool)
                .await
                .unwrap();
            // The application's pool enforces them (shared/infrastructure/db.rs).
            sqlx::query("PRAGMA foreign_keys = ON")
                .execute(&repo.pool)
                .await
                .unwrap();

            let deleted = repo.delete_procedure(&created.id).await.unwrap();

            assert!(!deleted, "{reference}");

            assert_eq!(rows_with_id(&repo, &created.id).await, 1, "{reference}");
        }
}

#[tokio::test]
async fn update_procedure_persists_changes() {
    let repo = setup().await;
    let created = repo
        .create_procedure(
            "p1".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-01"),
            5000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
    let updated = Procedure::restore(
        created.id.clone(),
        "p1".to_string(),
        None,
        "t1".to_string(),
        created.procedure_date,
        9999,
        PaymentMethod::Cash,
        None,
        None,
        None,
        ProcedureStatus::DirectlyPaid,
    );
    repo.update_procedure(updated).await.unwrap();
    let found = repo.read_procedure(&created.id).await.unwrap().unwrap();
    assert_eq!(found.billed_amount, 9999);
    assert_eq!(found.payment_status, ProcedureStatus::DirectlyPaid);
}

#[tokio::test]
async fn find_blocking_in_months_finds_none_in_an_empty_month() {
    let repo = setup().await;
    let result = repo
        .find_blocking_in_months(&["2026-01".to_string()])
        .await
        .unwrap();
    assert!(result.is_empty());
}

#[tokio::test]
async fn find_blocking_in_months_finds_a_reconciled_procedure_of_its_month_only() {
    let repo = setup().await;
    let created = repo
        .create_procedure(
            "p1".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-10"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Reconciled,
        )
        .await
        .unwrap();
    // Update to reconciled status
    let updated = Procedure::restore(
        created.id.clone(),
        "p1".to_string(),
        None,
        "t1".to_string(),
        created.procedure_date,
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Reconciled,
    );
    repo.update_procedure(updated).await.unwrap();
    let result = repo
        .find_blocking_in_months(&["2026-01".to_string()])
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].id, created.id);
    let other = repo
        .find_blocking_in_months(&["2026-02".to_string()])
        .await
        .unwrap();
    assert!(other.is_empty());
}

/// EXI-160: a month is blocked by every status `is_blocking` accepts, and by no other.
#[tokio::test]
async fn debt_031_a_month_is_blocked_by_every_blocking_status_and_no_other() {
    for status in ProcedureStatus::ALL {
        let repo = setup().await;
        repo.create_procedure(
            "p1".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-10"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            status,
        )
        .await
        .unwrap();

        let blocked = repo
            .find_blocking_in_months(&["2026-01".to_string()])
            .await
            .unwrap();
        assert_eq!(!blocked.is_empty(), status.is_blocking(), "{status:?}");
    }
}

/// EXI-161 (#621): a bank entry or a procedure refund naming a `CREATED`
/// procedure blocks its month.
#[tokio::test]
async fn test_621_exi_161_a_bank_entry_or_a_refund_record_blocks_the_month() {
    for link in [
            "INSERT INTO bank_transfer_procedure_link (id, bank_transfer_id, procedure_id) VALUES ('l1', 't1', 'proc-1')",
            "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, previous_payment_status) VALUES ('r1', 'proc-1', 'other', 'g1', 't1', '2026-01-20', 'CREATED')",
            "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, previous_payment_status) VALUES ('r1', 'other', 'proc-1', 'g1', 't1', '2026-01-20', 'CREATED')",
        ] {
            let repo = setup().await;
            let created = repo
                .create_procedure(
                    "p1".to_string(),
                    None,
                    "t1".to_string(),
                    d("2026-01-10"),
                    0,
                    PaymentMethod::None,
                    None,
                    None,
                    None,
                    ProcedureStatus::Created,
                )
                .await
                .unwrap();
            sqlx::query("UPDATE \"procedure\" SET id = 'proc-1' WHERE id = ?")
                .bind(&created.id)
                .execute(&repo.pool)
                .await
                .unwrap();
            sqlx::query(link).execute(&repo.pool).await.unwrap();

            let blocked = repo
                .find_blocking_in_months(&["2026-01".to_string()])
                .await
                .unwrap();
            assert_eq!(blocked.len(), 1, "{link}");
        }
}

#[tokio::test]
async fn delete_by_month_in_removes_all() {
    let repo = setup().await;
    repo.create_procedure(
        "p1".to_string(),
        None,
        "t1".to_string(),
        d("2026-02-05"),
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
        d("2026-02-15"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    let mut conn = repo.pool.acquire().await.unwrap();
    let deleted = SqliteProcedureRepository::delete_by_month_in(&mut conn, "2026-02")
        .await
        .expect("the month is deleted");
    drop(conn);
    assert_eq!(deleted, 2);
    let left = repo.read_all_procedures().await.unwrap();
    assert!(left.is_empty());
}

#[tokio::test]
async fn read_procedures_by_ids_returns_subset() {
    let repo = setup().await;
    let c1 = repo
        .create_procedure(
            "p1".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-01"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
    let c2 = repo
        .create_procedure(
            "p2".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-02"),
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
        "p3".to_string(),
        None,
        "t1".to_string(),
        d("2026-01-03"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    let found = repo
        .read_procedures_by_ids(&[c1.id.clone(), c2.id.clone()])
        .await
        .unwrap();
    assert_eq!(found.len(), 2);
}

#[tokio::test]
async fn update_batch_updates_multiple_in_transaction() {
    let repo = setup().await;
    let c1 = repo
        .create_procedure(
            "p1".into(),
            None,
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
    let c2 = repo
        .create_procedure(
            "p2".into(),
            None,
            "t1".into(),
            d("2026-01-11"),
            2000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

    let u1 = Procedure::restore(
        c1.id.clone(),
        "p1".into(),
        None,
        "t1".into(),
        c1.procedure_date,
        9999,
        PaymentMethod::Cash,
        None,
        None,
        None,
        ProcedureStatus::DirectlyPaid,
    );
    let u2 = Procedure::restore(
        c2.id.clone(),
        "p2".into(),
        None,
        "t1".into(),
        c2.procedure_date,
        8888,
        PaymentMethod::Check,
        None,
        None,
        None,
        ProcedureStatus::FundPaid,
    );

    let updated = repo.update_batch(vec![u1, u2]).await.unwrap();
    assert_eq!(updated.len(), 2);

    let r1 = repo.read_procedure(&c1.id).await.unwrap().unwrap();
    assert_eq!(r1.billed_amount, 9999);
    assert_eq!(r1.payment_method, PaymentMethod::Cash);
    let r2 = repo.read_procedure(&c2.id).await.unwrap().unwrap();
    assert_eq!(r2.payment_status, ProcedureStatus::FundPaid);
    assert_eq!(r2.payment_method, PaymentMethod::Check);
}

#[tokio::test]
async fn pro_340_pro_341_the_write_off_is_stored_and_undone() {
    let repo = setup().await;
    let procedure = written_off(&repo, "2026-06-10").await;

    let read = stored(&repo, &procedure.id).await;
    assert_eq!(read.written_off_on(), Some(d("2026-12-12")));
    repo.update_write_off(&read.undo_write_off().unwrap())
        .await
        .unwrap();
    let undone = stored(&repo, &procedure.id).await;

    assert_eq!(undone.written_off_on(), None);
}

#[tokio::test]
async fn pro_340_a_write_off_of_a_procedure_gone_stores_nothing() {
    let repo = setup().await;
    let procedure = created(&repo, "2026-06-10").await;
    repo.delete_procedure(&procedure.id).await.unwrap();

    let written_off = procedure.write_off(d("2026-12-12")).unwrap();
    let stored = repo.update_write_off(&written_off).await.unwrap();

    assert!(!stored);
}

#[tokio::test]
async fn pro_343_343ba_343bb_an_update_keeps_the_write_off_while_it_holds_and_clears_it_after() {
    let repo = setup().await;
    let procedure = written_off(&repo, "2026-06-10").await;

    // PRO-343B, PRO-343Ba: a partial payment leaves it unpaid — still written off.
    let mut partial = stored(&repo, &procedure.id).await;
    partial.payment_status = ProcedureStatus::PartiallyReconciled;
    partial.paid_amount = Some(60_000);
    repo.update_batch(vec![partial.clone()]).await.unwrap();
    assert_eq!(
        stored(&repo, &procedure.id).await.written_off_on(),
        Some(d("2026-12-12"))
    );

    // PRO-343Bb: « Partiellement réglé », its transfer deleted — back to
    // partially reconciled, still awaited, still written off.
    let mut fund_paid = partial.clone();
    fund_paid.payment_status = ProcedureStatus::PartiallyFundPaid;
    repo.update_procedure(fund_paid).await.unwrap();
    repo.update_procedure(partial.clone()).await.unwrap();
    assert_eq!(
        stored(&repo, &procedure.id).await.written_off_on(),
        Some(d("2026-12-12")),
        "PRO-343Bb"
    );

    // PRO-343a: paid in full — cleared in the same write.
    let mut paid = partial;
    paid.payment_status = ProcedureStatus::Reconciled;
    paid.paid_amount = Some(100_000);
    repo.update_procedure(paid.clone()).await.unwrap();
    assert_eq!(stored(&repo, &procedure.id).await.written_off_on(), None);

    // PRO-343A: the payment removed, the write-off does not come back.
    let reverted = paid.clear_payment_info().revert_direct_payment();
    let reverted = reverted.with_stored_write_off(Some(d("2026-12-12")));
    repo.update_procedure(reverted).await.unwrap();
    assert_eq!(stored(&repo, &procedure.id).await.written_off_on(), None);
}

#[tokio::test]
async fn pro_344_the_written_off_procedures_whatever_their_month_by_date() {
    let repo = setup().await;
    let september = written_off(&repo, "2026-09-03").await;
    let june = written_off(&repo, "2026-06-10").await;
    created(&repo, "2026-07-01").await;

    let ids: Vec<String> = repo
        .find_written_off()
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();

    assert_eq!(ids, vec![june.id, september.id]);
}

#[tokio::test]
async fn pro_170_the_written_off_procedures_of_one_date_keep_the_order_they_were_recorded_in() {
    let repo = setup().await;
    let mut recorded = Vec::new();
    for _ in 0..8 {
        recorded.push(written_off(&repo, "2026-09-03").await.id);
    }
    // An index that reads the rows in another order: only the query's own order holds.
    sqlx::query(
        r#"CREATE INDEX by_date_then_id ON "procedure"(procedure_date, id) WHERE written_off_on IS NOT NULL"#,
    )
    .execute(&repo.pool)
    .await
    .unwrap();

    let ids: Vec<String> = repo
        .find_written_off()
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();

    assert_eq!(ids, recorded);
}

#[tokio::test]
async fn payment_method_roundtrip_all_variants() {
    let repo = setup().await;
    let methods = vec![
        PaymentMethod::Cash,
        PaymentMethod::Check,
        PaymentMethod::BankCard,
        PaymentMethod::BankTransfer,
    ];
    for method in methods {
        let created = repo
            .create_procedure(
                "p1".into(),
                None,
                "t1".into(),
                d("2026-01-15"),
                1000,
                method,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();
        let found = repo.read_procedure(&created.id).await.unwrap().unwrap();
        assert_eq!(found.payment_method, method);
        repo.delete_procedure(&created.id).await.unwrap();
    }
}
