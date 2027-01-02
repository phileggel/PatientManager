use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use super::*;

fn ids(of: &[&str]) -> Vec<String> {
    of.iter().map(|id| id.to_string()).collect()
}

/// Two entries, each linked to a group and a procedure of its own.
async fn two_linked_entries() -> SqliteBankEntryLinkRepository {
    let options = SqliteConnectOptions::new()
        .in_memory(true)
        .foreign_keys(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    let mut conn = pool.acquire().await.unwrap();
    for n in ["1", "2"] {
        let entry = format!("entry-{n}");
        let groups = [format!("group-{n}")];
        let procedures = [format!("procedure-{n}")];
        SqliteBankEntryLinkRepository::link_fund_groups_in(&mut conn, &entry, &groups)
            .await
            .unwrap();
        SqliteBankEntryLinkRepository::link_procedures_in(&mut conn, &entry, &procedures)
            .await
            .unwrap();
    }
    drop(conn);
    SqliteBankEntryLinkRepository::new(pool)
}

/// EXI-164
#[tokio::test]
async fn find_entries_of_fund_groups_pairs_the_settled_ones_and_none_for_no_id() {
    let repo = two_linked_entries().await;

    let found = repo
        .find_entries_of_fund_groups(&ids(&["group-2", "unsettled"]))
        .await
        .unwrap();
    let none = repo.find_entries_of_fund_groups(&[]).await.unwrap();

    assert_eq!(found, [("group-2".to_string(), "entry-2".to_string())]);
    assert!(none.is_empty());
}

/// EXI-164
#[tokio::test]
async fn find_entries_of_procedures_pairs_the_paid_ones_and_none_for_no_id() {
    let repo = two_linked_entries().await;

    let found = repo
        .find_entries_of_procedures(&ids(&["procedure-1", "unpaid"]))
        .await
        .unwrap();
    let none = repo.find_entries_of_procedures(&[]).await.unwrap();

    assert_eq!(found, [("procedure-1".to_string(), "entry-1".to_string())]);
    assert!(none.is_empty());
}

/// PRO-361 — a cash entry that pays one procedure alone, whoever recorded it.
#[tokio::test]
async fn pro_361_find_own_cash_payments_leaves_out_a_shared_one_and_another_type() {
    let repo = two_linked_entries().await;
    for (entry, transfer_type) in [
        ("entry-1", "CASH"),
        ("entry-2", "CHECK"),
        ("shared", "CASH"),
        ("own", "CASH"),
    ] {
        sqlx::query(
            "INSERT INTO bank_transfer (id, transfer_date, amount, transfer_type, bank_account_id)
             VALUES (?, '2026-12-14', 45000, ?, 'cash-account-default')",
        )
        .bind(entry)
        .bind(transfer_type)
        .execute(&repo.pool)
        .await
        .unwrap();
    }
    let mut conn = repo.pool.acquire().await.unwrap();
    for (entry, procedures) in [
        ("shared", ids(&["procedure-3", "procedure-4"])),
        ("own", ids(&["procedure-5"])),
    ] {
        SqliteBankEntryLinkRepository::link_procedures_in(&mut conn, entry, &procedures)
            .await
            .unwrap();
    }
    drop(conn);

    let mut all = repo.find_own_cash_payments(None).await.unwrap();
    all.sort();
    let one = repo
        .find_own_cash_payments(Some("procedure-5"))
        .await
        .unwrap();
    let shared = repo
        .find_own_cash_payments(Some("procedure-3"))
        .await
        .unwrap();

    let own = ("procedure-5".to_string(), "own".to_string());
    let first = ("procedure-1".to_string(), "entry-1".to_string());
    assert_eq!(all, [first, own.clone()]);
    assert_eq!(one, [own]);
    assert!(shared.is_empty());
}
