//! Ticket #503 — two accounts never share a name
//! (BAC-013): a create or an edit to a taken name is refused with its own
//! error and saves nothing, while a deleted account's name can be used again;
//! an unknown or deleted account is not edited (BAC-030). An IBAN typed with
//! spaces is the same IBAN (BAC-012), and each change is announced (BAC-015).

use std::sync::Arc;

use patient_manager_app::{
    context::bank::{BankAccountService, BankError, SqliteBankAccountRepository},
    shared::event_bus::{BankAccountUpdated, EventBus},
};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

async fn make_pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("in-memory SQLite pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    pool
}

fn service(pool: &SqlitePool) -> BankAccountService {
    BankAccountService::new(
        Arc::new(SqliteBankAccountRepository::new(pool.clone())),
        Arc::new(EventBus::new()),
    )
}

async fn names(pool: &SqlitePool) -> Vec<String> {
    service(pool)
        .read_all_accounts()
        .await
        .expect("the accounts are read")
        .into_iter()
        .map(|a| a.name)
        .collect()
}

#[tokio::test]
async fn test_create_account_with_a_taken_name_is_refused() {
    let pool = make_pool().await;
    let service = service(&pool);
    service
        .create_account("Main".into(), None)
        .await
        .expect("the first account is created");

    let err = service
        .create_account("Main".into(), None)
        .await
        .expect_err("a taken name must be refused");

    assert!(
        matches!(err, BankError::BankAccountNameAlreadyUsed),
        "{err:?}"
    );
    assert_eq!(
        names(&pool).await.iter().filter(|n| *n == "Main").count(),
        1
    );
}

/// BAC-059 — An account the user creates is a `bank` one.
#[tokio::test]
async fn bac_059_a_created_account_is_stored_as_a_bank_one() {
    let pool = make_pool().await;

    let created = service(&pool)
        .create_account("Main".into(), None)
        .await
        .expect("the account is created");

    let stored: String = sqlx::query_scalar("SELECT account_type FROM bank_account WHERE id = ?")
        .bind(&created.id)
        .fetch_one(&pool)
        .await
        .expect("read the account");
    assert_eq!(stored, "bank");
}

#[tokio::test]
async fn test_update_account_to_a_taken_name_is_refused() {
    let pool = make_pool().await;
    let service = service(&pool);
    service
        .create_account("Main".into(), None)
        .await
        .expect("the first account is created");
    let other = service
        .create_account("Other".into(), None)
        .await
        .expect("the second account is created");

    let err = service
        .update_account(other.id.clone(), "Main".into(), None)
        .await
        .expect_err("a taken name must be refused");

    assert!(
        matches!(err, BankError::BankAccountNameAlreadyUsed),
        "{err:?}"
    );
    let kept = service
        .read_account(&other.id)
        .await
        .expect("the account is kept");
    assert_eq!(kept.name, "Other");
}

#[tokio::test]
async fn test_create_account_with_surrounding_spaces_on_a_taken_name_is_refused() {
    let pool = make_pool().await;
    let service = service(&pool);
    service
        .create_account("Main".into(), None)
        .await
        .expect("the first account is created");

    let err = service
        .create_account(" Main ".into(), None)
        .await
        .expect_err("the spaces around a taken name are dropped before the comparison");

    assert!(
        matches!(err, BankError::BankAccountNameAlreadyUsed),
        "{err:?}"
    );
}

#[tokio::test]
async fn test_create_account_with_a_name_differing_in_case_succeeds() {
    let pool = make_pool().await;
    let service = service(&pool);
    service
        .create_account("Main".into(), None)
        .await
        .expect("the first account is created");

    service
        .create_account("main".into(), None)
        .await
        .expect("names are compared with their case");

    let names = names(&pool).await;
    assert!(names.contains(&"Main".to_string()) && names.contains(&"main".to_string()));
}

#[tokio::test]
async fn test_create_account_with_a_deleted_account_name_succeeds() {
    let pool = make_pool().await;
    let service = service(&pool);
    let deleted = service
        .create_account("Main".into(), None)
        .await
        .expect("the first account is created");
    service
        .delete_account(&deleted.id)
        .await
        .expect("the account is deleted");

    service
        .create_account("Main".into(), None)
        .await
        .expect("a deleted account's name can be used again");

    assert!(names(&pool).await.contains(&"Main".to_string()));
}

#[tokio::test]
async fn test_update_account_unknown_or_deleted_is_refused() {
    let pool = make_pool().await;
    let service = service(&pool);
    let deleted = service
        .create_account("Closed".into(), None)
        .await
        .expect("the account is created");
    service
        .delete_account(&deleted.id)
        .await
        .expect("the account is deleted");

    for id in [deleted.id.clone(), "missing".to_string()] {
        let err = service
            .update_account(id, "Renamed".into(), None)
            .await
            .expect_err("only an account that is not deleted is edited");
        assert!(
            matches!(err, BankError::BankAccountNotFound { .. }),
            "{err:?}"
        );
    }
    assert!(!names(&pool).await.contains(&"Renamed".to_string()));
}

// BAC-013 — uniqueness covers the user's accounts only: a technical account's
// name is free (#518).
#[tokio::test]
async fn test_518_a_technical_account_name_is_free() {
    let pool = make_pool().await;

    for name in ["cash", "check", "card"] {
        service(&pool)
            .create_account(name.to_string(), None)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }

    let (stored,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM bank_account WHERE name = 'check'")
            .fetch_one(&pool)
            .await
            .expect("count");
    assert_eq!(stored, 2, "the technical account and the user's");
    assert_eq!(
        names(&pool).await.len(),
        3,
        "only the user's accounts are listed"
    );
}

// BAC-012 — an IBAN is compared once its spaces are removed, so the same IBAN
// typed with spaces is taken (BAC-014).
#[tokio::test]
async fn test_create_account_with_a_taken_iban_typed_with_spaces_is_refused() {
    let pool = make_pool().await;
    let accounts = service(&pool);
    accounts
        .create_account("Main".into(), Some("FR7612345678".into()))
        .await
        .expect("the first account is created");

    let err = accounts
        .create_account("Other".into(), Some("FR76 1234 5678".into()))
        .await
        .expect_err("the IBAN is taken");

    assert!(matches!(err, BankError::IbanAlreadyUsed), "{err:?}");
}

// BAC-041 — a deleted account is really deleted: its IBAN can be used again,
// by a new account or by an edit (#584).
#[tokio::test]
async fn test_584_a_deleted_accounts_iban_can_be_used_again() {
    let pool = make_pool().await;
    let accounts = service(&pool);
    let deleted = accounts
        .create_account("Main".into(), Some("FR7612345678".into()))
        .await
        .expect("the first account is created");
    accounts
        .delete_account(&deleted.id)
        .await
        .expect("the account is deleted");

    let again = accounts
        .create_account("Main".into(), Some("FR7612345678".into()))
        .await
        .expect("a deleted account's IBAN can be used again");
    accounts
        .delete_account(&again.id)
        .await
        .expect("the second account is deleted");
    let other = accounts
        .create_account("Other".into(), None)
        .await
        .expect("an account without IBAN is created");
    accounts
        .update_account(other.id, "Other".into(), Some("FR7612345678".into()))
        .await
        .expect("an edit can take a deleted account's IBAN");

    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bank_account WHERE id IN (?, ?)")
        .bind(&deleted.id)
        .bind(&again.id)
        .fetch_one(&pool)
        .await
        .expect("the rows are counted");
    assert_eq!(rows, 0, "a deleted account leaves the database");
}

// BAC-015 — a create, an edit and a deletion each announce the change.
#[tokio::test]
async fn test_each_account_change_publishes_bank_account_updated() {
    let pool = make_pool().await;
    let bus = Arc::new(EventBus::new());
    let accounts = BankAccountService::new(
        Arc::new(SqliteBankAccountRepository::new(pool.clone())),
        bus.clone(),
    );
    let mut updates = bus.subscribe::<BankAccountUpdated>().expect("subscribe");

    let created = accounts
        .create_account("Main".into(), None)
        .await
        .expect("created");
    let after_create = updates.try_recv();
    accounts
        .update_account(created.id.clone(), "Renamed".into(), None)
        .await
        .expect("edited");
    let after_update = updates.try_recv();
    accounts.delete_account(&created.id).await.expect("deleted");
    let after_delete = updates.try_recv();

    assert!(after_create.is_ok(), "create: {after_create:?}");
    assert!(after_update.is_ok(), "update: {after_update:?}");
    assert!(after_delete.is_ok(), "delete: {after_delete:?}");
}
