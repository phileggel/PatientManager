use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use super::*;

async fn make_pool() -> sqlx::SqlitePool {
    let opts = SqliteConnectOptions::new()
        .in_memory(true)
        .foreign_keys(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    pool
}

impl SqliteFundPaymentRepository {
    /// Seeds a group and its lines, as a unit of work writes them.
    async fn create_group(
        &self,
        fund_id: String,
        payment_date: chrono::NaiveDate,
        total_amount: i64,
        procedure_ids: Vec<String>,
    ) -> anyhow::Result<FundPaymentGroup> {
        let group = FundPaymentGroup::new(fund_id, payment_date, total_amount, procedure_ids)?;
        let mut conn = self.pool.acquire().await?;
        Self::insert_group_in(&mut conn, &group).await?;
        Ok(group)
    }
}

async fn setup_fund_repo() -> SqliteFundRepository {
    SqliteFundRepository {
        pool: make_pool().await,
    }
}

async fn setup_payment_repos() -> (SqliteFundRepository, SqliteFundPaymentRepository) {
    let pool = make_pool().await;
    (
        SqliteFundRepository { pool: pool.clone() },
        SqliteFundPaymentRepository { pool },
    )
}

// --- SqliteFundRepository ---

#[tokio::test]
async fn create_and_read_fund() {
    let repo = setup_fund_repo().await;
    let fund = repo.create_fund("75", "CPAM 75").await.unwrap();
    assert!(!fund.id.is_empty());

    let found = repo.read_fund(&fund.id).await.unwrap().unwrap();
    assert_eq!(found.fund_identifier, "75");
    assert_eq!(found.name, "CPAM 75");
}

#[tokio::test]
async fn read_fund_returns_none_for_unknown_id() {
    let repo = setup_fund_repo().await;
    assert!(repo.read_fund("no-such-id").await.unwrap().is_none());
}

#[tokio::test]
async fn read_all_funds_returns_all_active() {
    let repo = setup_fund_repo().await;
    repo.create_fund("75", "CPAM 75").await.unwrap();
    repo.create_fund("59", "CPAM 59").await.unwrap();
    let all = repo.read_all_funds().await.unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn test_debt_008_read_all_funds_sorted_by_name_ignoring_case_and_accents() {
    let repo = setup_fund_repo().await;
    for (identifier, name) in [
        ("1", "mutuelle b"),
        ("2", "Élan"),
        ("3", "Zenith"),
        ("4", "caisse"),
        ("6", "Mutuelle A"),
        ("5", "Mutuelle A"),
    ] {
        repo.create_fund(identifier, name).await.unwrap();
    }
    let order: Vec<(String, String)> = repo
        .read_all_funds()
        .await
        .unwrap()
        .into_iter()
        .map(|f| (f.name, f.fund_identifier))
        .collect();
    let expected = [
        ("caisse", "4"),
        ("Élan", "2"),
        ("Mutuelle A", "5"),
        ("Mutuelle A", "6"),
        ("mutuelle b", "1"),
        ("Zenith", "3"),
    ];
    assert_eq!(order, expected.map(|(n, i)| (n.to_string(), i.to_string())));
}

#[tokio::test]
async fn create_fund_rejects_duplicate_identifier() {
    let repo = setup_fund_repo().await;
    repo.create_fund("75", "CPAM 75").await.unwrap();
    let err = repo.create_fund("75", "CPAM 75 bis").await.unwrap_err();
    assert!(err.to_string().contains("already exists"));
}

#[tokio::test]
async fn update_fund_persists_name_change() {
    let repo = setup_fund_repo().await;
    let fund = repo.create_fund("75", "CPAM 75").await.unwrap();
    let updated = fund
        .edit("75".to_string(), "CPAM Paris".to_string())
        .unwrap();
    repo.update_fund(updated).await.unwrap();

    let read = repo.read_fund(&fund.id).await.unwrap().unwrap();
    assert_eq!(read.name, "CPAM Paris");
}

#[tokio::test]
async fn test_590_delete_fund_really_deletes_and_frees_the_identifier() {
    let repo = setup_fund_repo().await;
    let fund = repo.create_fund("75", "CPAM 75").await.unwrap();
    let mut conn = repo.pool.acquire().await.unwrap();
    let deleted = SqliteFundRepository::delete_in(&mut conn, &fund.id)
        .await
        .unwrap();
    drop(conn);

    assert!(deleted);
    assert!(repo.read_fund(&fund.id).await.unwrap().is_none());
    assert!(repo.read_all_funds().await.unwrap().is_empty());
    assert!(repo.create_fund("75", "CPAM 75").await.is_ok());
}

// --- SqliteFundPaymentRepository ---

#[tokio::test]
async fn create_group_and_read_group() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();

    let group = payment_repo
        .create_group(
            fund.id.clone(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec![],
        )
        .await
        .unwrap();

    assert!(!group.id.is_empty());
    let read = payment_repo.read_group(&group.id).await.unwrap().unwrap();
    assert_eq!(read.fund_id, fund.id);
    assert_eq!(read.total_amount, 10000);
    assert_eq!(read.status, FundPaymentGroupStatus::Active);
}

#[tokio::test]
async fn read_group_returns_none_for_unknown_id() {
    let (_, payment_repo) = setup_payment_repos().await;
    assert!(payment_repo
        .read_group("no-such-id")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn read_groups_gives_the_known_ones_each_with_its_lines() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();
    let date = chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
    let mut ids = Vec::new();
    for procedure_id in ["p1", "p2", "p3"] {
        let group = payment_repo
            .create_group(fund.id.clone(), date, 10000, vec![procedure_id.to_string()])
            .await
            .unwrap();
        ids.push(group.id);
    }

    let asked = [ids[2].clone(), "no-such-id".to_string(), ids[0].clone()];
    let groups = payment_repo.read_groups(&asked).await.unwrap();

    let mut read: Vec<(&str, Vec<&str>)> = (groups.iter())
        .map(|group| {
            let lines = group.lines.iter();
            let procedure_ids = lines.map(|line| line.procedure_id.as_str()).collect();
            (group.id.as_str(), procedure_ids)
        })
        .collect();
    read.sort_by_key(|(_, procedure_ids)| procedure_ids[0]);
    assert_eq!(
        read,
        [(ids[0].as_str(), vec!["p1"]), (ids[2].as_str(), vec!["p3"])]
    );
}

#[tokio::test]
async fn read_all_groups_gives_each_its_own_lines() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();
    let date = chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
    let mut expected = Vec::new();
    for ids in [vec!["p1", "p2"], vec!["p3"], vec![]] {
        let ids: Vec<String> = ids.into_iter().map(String::from).collect();
        let group = payment_repo
            .create_group(fund.id.clone(), date, 10000, ids.clone())
            .await
            .unwrap();
        expected.push((group.id, ids));
    }

    let groups = payment_repo.read_all_groups().await.unwrap();

    let mut read: Vec<(String, Vec<String>)> = (groups.into_iter())
        .map(|group| {
            let mut ids: Vec<String> = group.lines.into_iter().map(|l| l.procedure_id).collect();
            ids.sort_unstable();
            (group.id, ids)
        })
        .collect();
    read.sort_unstable();
    expected.sort_unstable();
    assert_eq!(read, expected);
}

/// #548 — an edit writes the date and total and replaces the lines.
#[tokio::test]
async fn update_group_in_writes_the_date_the_total_and_the_lines() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();
    let group = payment_repo
        .create_group(
            fund.id.clone(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec!["p1".to_string()],
        )
        .await
        .unwrap();

    let updated = FundPaymentGroup::with_id(
        group.id.clone(),
        fund.id.clone(),
        chrono::NaiveDate::from_ymd_opt(2026, 1, 20).unwrap(),
        20000,
        vec!["p2".to_string(), "p3".to_string()],
    )
    .unwrap();
    let mut conn = payment_repo.pool.acquire().await.unwrap();
    SqliteFundPaymentRepository::update_group_in(&mut conn, &updated)
        .await
        .unwrap();
    drop(conn);

    let read = payment_repo.read_group(&group.id).await.unwrap().unwrap();
    assert_eq!(read.total_amount, 20000);
    assert_eq!(read.payment_date.to_string(), "2026-01-20");
    let mut lines: Vec<String> = read.lines.into_iter().map(|l| l.procedure_id).collect();
    lines.sort();
    assert_eq!(lines, ["p2", "p3"]);
}

/// #548 — an edit of a group that is gone is refused, not ignored.
#[tokio::test]
async fn update_group_in_refuses_a_group_that_is_gone() {
    let (_, payment_repo) = setup_payment_repos().await;
    let gone = FundPaymentGroup::new(
        "f".to_string(),
        chrono::NaiveDate::from_ymd_opt(2026, 1, 20).unwrap(),
        1,
        vec![],
    )
    .unwrap();
    let mut conn = payment_repo.pool.acquire().await.unwrap();

    assert!(
        SqliteFundPaymentRepository::update_group_in(&mut conn, &gone)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn update_group_status_to_bank_paid() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();
    let group = payment_repo
        .create_group(
            fund.id.clone(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec![],
        )
        .await
        .unwrap();

    payment_repo
        .update_group_status(&group.id, FundPaymentGroupStatus::BankPaid)
        .await
        .unwrap();

    let read = payment_repo.read_group(&group.id).await.unwrap().unwrap();
    assert_eq!(read.status, FundPaymentGroupStatus::BankPaid);
    assert!(read.is_locked);
}

#[tokio::test]
async fn test_586_delete_group_really_deletes_it() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();
    let group = payment_repo
        .create_group(
            fund.id.clone(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec![],
        )
        .await
        .unwrap();

    let mut conn = payment_repo.pool.acquire().await.unwrap();
    SqliteFundPaymentRepository::delete_group_in(&mut conn, &group.id)
        .await
        .unwrap();
    drop(conn);
    assert!(payment_repo.read_group(&group.id).await.unwrap().is_none());
    assert!(payment_repo.read_all_groups().await.unwrap().is_empty());
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fund_payment_group WHERE id = ?")
        .bind(&group.id)
        .fetch_one(&payment_repo.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "the row is gone, not flagged");
}

#[tokio::test]
async fn find_equal_group_ids_gives_every_group_of_the_same_fund_date_and_total() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();
    let mut equal = Vec::new();
    for (day, total) in [(15, 10_000), (15, 10_000), (16, 10_000), (15, 20_000)] {
        let on = chrono::NaiveDate::from_ymd_opt(2026, 1, day).unwrap();
        let group = payment_repo
            .create_group(fund.id.clone(), on, total, vec![])
            .await
            .unwrap();
        if (day, total) == (15, 10_000) {
            equal.push(group.id);
        }
    }
    equal.sort();

    let found = payment_repo
        .find_equal_group_ids(&fund.id, "2026-01-15", 10_000)
        .await
        .unwrap();

    assert_eq!(found, equal);
}

#[tokio::test]
async fn insert_group_in_stores_bank_paid_status_and_origin() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();

    let group = FundPaymentGroup::restore(
        "refund-group-1".to_string(),
        fund.id.clone(),
        chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        -5000,
        vec![],
        FundPaymentGroupStatus::BankPaid,
        GroupOrigin::Refund,
    );

    let mut conn = payment_repo.pool.acquire().await.unwrap();
    SqliteFundPaymentRepository::insert_group_in(&mut conn, &group)
        .await
        .unwrap();
    drop(conn);
    let read = payment_repo.read_group(&group.id).await.unwrap().unwrap();
    assert_eq!(read.status, FundPaymentGroupStatus::BankPaid);
    assert!(read.is_locked);
    assert_eq!(read.origin, GroupOrigin::Refund);
}

#[tokio::test]
async fn create_group_with_procedure_lines_reads_back() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();

    let group = payment_repo
        .create_group(
            fund.id.clone(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec!["proc-1".to_string(), "proc-2".to_string()],
        )
        .await
        .unwrap();

    assert_eq!(group.lines.len(), 2);
    let lines = payment_repo
        .read_group(&group.id)
        .await
        .unwrap()
        .unwrap()
        .lines;
    assert_eq!(lines.len(), 2);
    let read = payment_repo.read_group(&group.id).await.unwrap().unwrap();
    assert_eq!(read.origin, GroupOrigin::Payment);
}

#[tokio::test]
async fn ref_070_a_procedure_finds_its_group_until_its_line_is_gone() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();
    let group = payment_repo
        .create_group(
            fund.id.clone(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec!["proc-1".to_string()],
        )
        .await
        .unwrap();

    let found = payment_repo.find_group_id_by_procedure("proc-1").await;
    assert_eq!(found.unwrap().as_deref(), Some(group.id.as_str()));
    let other = payment_repo.find_group_id_by_procedure("proc-2").await;
    assert_eq!(other.unwrap(), None);

    let mut conn = payment_repo.pool.acquire().await.unwrap();
    SqliteFundPaymentRepository::delete_lines_in(&mut conn, &group.id)
        .await
        .unwrap();
    drop(conn);
    let gone = payment_repo.find_group_id_by_procedure("proc-1").await;
    assert_eq!(gone.unwrap(), None);
}

#[tokio::test]
async fn delete_lines_in_removes_all_lines() {
    let (fund_repo, payment_repo) = setup_payment_repos().await;
    let fund = fund_repo.create_fund("75", "CPAM 75").await.unwrap();
    let group = payment_repo
        .create_group(
            fund.id.clone(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec!["proc-a".to_string(), "proc-b".to_string()],
        )
        .await
        .unwrap();

    let mut conn = payment_repo.pool.acquire().await.unwrap();
    SqliteFundPaymentRepository::delete_lines_in(&mut conn, &group.id)
        .await
        .unwrap();
    drop(conn);

    let lines = payment_repo
        .read_group(&group.id)
        .await
        .unwrap()
        .unwrap()
        .lines;
    assert!(lines.is_empty());
}
