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
