use std::sync::Arc;

use tauri::State;

use super::{BankAccount, BankAccountService, BankEntry, BankEntryService, BankError};

// ============ BankEntry Tauri Commands ============

/// Tauri command: Read the direct payments received, with account info
#[tauri::command]
#[specta::specta]
pub async fn read_direct_payments(
    service: State<'_, Arc<BankEntryService>>,
) -> Result<Vec<BankEntry>, BankError> {
    service.read_direct_payments().await
}

// ============ BankAccount Tauri Commands ============

/// Tauri command: Create a new bank account
#[tauri::command]
#[specta::specta]
pub async fn create_bank_account(
    name: String,
    iban: Option<String>,
    service: State<'_, Arc<BankAccountService>>,
) -> Result<BankAccount, BankError> {
    service.create_account(name, iban).await
}

/// Tauri command: Read all bank accounts
#[tauri::command]
#[specta::specta]
pub async fn read_all_bank_accounts(
    service: State<'_, Arc<BankAccountService>>,
) -> Result<Vec<BankAccount>, BankError> {
    service.read_all_accounts().await
}

/// Tauri command: Update a bank account
#[tauri::command]
#[specta::specta]
pub async fn update_bank_account(
    id: String,
    name: String,
    iban: Option<String>,
    service: State<'_, Arc<BankAccountService>>,
) -> Result<BankAccount, BankError> {
    service.update_account(id, name, iban).await
}

/// Tauri command: Delete a bank account
#[tauri::command]
#[specta::specta]
pub async fn delete_bank_account(
    id: String,
    service: State<'_, Arc<BankAccountService>>,
) -> Result<(), BankError> {
    service.delete_account(&id).await
}
