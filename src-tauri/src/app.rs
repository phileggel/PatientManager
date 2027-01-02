//! The Tauri shell's composition root: it builds the services and hands them to the
//! window. Part of the `app` feature only (B47); the core does not see it.

use crate::context::fund::SqliteFundRepository;
use crate::context::patient::{PatientService, SqlitePatientRepository};
use crate::context::procedure::ProcedureTypeService;
use anyhow::{Context, Result};
use std::sync::Arc;
use std::{fs, path::PathBuf};
use tauri::{AppHandle, Manager};
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

use crate::context::bank::{
    BankAccountService, BankEntryService, SqliteBankAccountRepository,
    SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
};
use crate::context::fund::FundService;
use crate::context::procedure::{
    ProcedureService, SqliteProcedureRefundRepository, SqliteProcedureRepository,
    SqliteProcedureTypeRepository,
};

use crate::context::fund::{FundPaymentService, SqliteFundPaymentRepository};
use crate::shared::db_diagnostics::SqliteDatabaseDiagnostics;
use crate::shared::event_bus::*;
use crate::shared::import_memory::{
    forget_what_names_nothing, SqliteBankFundLabelMappingRepository,
    SqliteExcelAmountMappingRepository,
};
use crate::shared::logger::*;
use crate::shared::uow::SqlxTransactionManager;
use crate::use_cases::bank_manual_match::BankManualMatchOrchestrator;
use crate::use_cases::bank_statement_reconciliation::BankStatementOrchestrator;
use crate::use_cases::db_backup::{AutomaticBackupService, DbBackupOrchestrator};
use crate::use_cases::diagnostic_report::{
    reset_log_on_version_change, DiagnosticReportOrchestrator, StartupFailure,
    StartupFailureReport, START_LINE,
};
use crate::use_cases::excel_import::{
    AmountMappingOrchestrator, BlockedMonthReader, ExcelImportOrchestrator,
};
use crate::use_cases::fund_payment_manual_management::FundPaymentManualManagementOrchestrator;
use crate::use_cases::fund_payment_reconciliation::statement_copy::StatementCopyService;
use crate::use_cases::fund_payment_reconciliation::{
    FundPaymentReconciliationOrchestrator, ReconciliationService,
};
use crate::use_cases::overpayment::OverpaymentOrchestrator;
use crate::use_cases::patient_duplicates::PatientDuplicatesOrchestrator;
use crate::use_cases::procedure_orchestration::{
    DeletionOrchestrator, ProcedureOrchestrationService,
};

/// Initialize the application backend
///
/// Sets up the database connection, creates application services,
/// and registers them with Tauri state management. A start-up that fails does not
/// close the application: the failure is held for the window to read (DGR-040, DGR-045).
#[expect(
    clippy::too_many_lines,
    reason = "the wiring of the app, one service after the other"
)]
pub async fn initialize_app<R: tauri::Runtime>(app: &AppHandle<R>) {
    // Before tracing exists, a failure is held but logged nowhere (DGR-045).
    let dirs = match create_app_dirs(app) {
        Ok(dirs) => dirs,
        Err(e) => return record_startup_failure(app, StartupFailure::other(&e), None),
    };
    // DGR-023 — the report of a failed start-up refuses these folders too.
    crate::shared::secure_path::refuse_app_dirs(&[&dirs.local_data_dir, &dirs.log_dir]);

    // DGR-030 — a log written by another version is emptied before logging
    // starts. A failure here must not stop the app: the old log is kept.
    let log_reset = reset_log_on_version_change(&dirs.log_dir, env!("CARGO_PKG_VERSION"));

    // Initialize tracing with file logging
    if let Err(e) = initialize_tracing(&dirs.log_dir) {
        return record_startup_failure(app, StartupFailure::other(&e), None);
    }
    let log_file = dirs.log_dir.join("app.log");
    if let Err(e) = log_reset {
        tracing::warn!(target: BACKEND, err = ?e, "Could not reset the log of a previous version");
    }
    tracing::info!(
        target: BACKEND,
        version = env!("CARGO_PKG_VERSION"),
        build_os = std::env::consts::OS,
        "{}",
        START_LINE
    );
    tracing::trace!(target: BACKEND, data_dir = %dirs.local_data_dir.display(), log_dir = %dirs.log_dir.display(), "Application directories");

    // Check if database reset is requested (honoured in a debug build only, see `Database::new`)
    let is_db_reset = std::env::var("RESET_DATABASE")
        .map(|val| val.to_lowercase() == "true" || val == "1")
        .unwrap_or(false);

    let db = match crate::shared::Database::new_with_steps(
        dirs.local_data_dir.clone(),
        is_db_reset,
        // BSM-038A (#732) — a group settled by several bank entries is repaired
        // before migration 20261114 would stop on it.
        &[crate::context::bank::unlink_group_double_links],
    )
    .await
    {
        Ok(db) => Arc::new(db),
        Err(e) => {
            tracing::error!(
                target: BACKEND,
                stage = ?e.stage,
                migration_version = ?e.migration_version,
                backup_taken = e.backup_taken,
                cause = %e.first_cause(),
                "The database could not be made ready: the start-up failure page is shown"
            );
            let failure = StartupFailure::from_database(&e);
            return record_startup_failure(app, failure, Some(log_file));
        }
    };
    tracing::info!(target: BACKEND, "Database initialized successfully");
    app.manage(db.clone());
    forget_what_names_nothing(db.get_pool()).await;

    // Initialize event bus with broadcast channels for each event type
    let event_bus = Arc::new(EventBus::new());

    // Create and spawn event observers for each event type
    if let Ok(rx) = event_bus.subscribe::<PatientUpdated>() {
        EventObserver::<_, PatientUpdated>::new(app.clone(), rx).spawn("patient_updated");
    }
    if let Ok(rx) = event_bus.subscribe::<FundUpdated>() {
        EventObserver::<_, FundUpdated>::new(app.clone(), rx).spawn("fund_updated");
    }
    if let Ok(rx) = event_bus.subscribe::<ProcedureUpdated>() {
        EventObserver::<_, ProcedureUpdated>::new(app.clone(), rx).spawn("procedure_updated");
    }
    if let Ok(rx) = event_bus.subscribe::<ProcedureTypeUpdated>() {
        EventObserver::<_, ProcedureTypeUpdated>::new(app.clone(), rx)
            .spawn("procedure_type_updated");
    }
    if let Ok(rx) = event_bus.subscribe::<FundPaymentGroupUpdated>() {
        EventObserver::<_, FundPaymentGroupUpdated>::new(app.clone(), rx)
            .spawn("fund_payment_group_updated");
    }
    if let Ok(rx) = event_bus.subscribe::<BankEntryUpdated>() {
        EventObserver::<_, BankEntryUpdated>::new(app.clone(), rx).spawn("banktransfer_updated");
    }
    if let Ok(rx) = event_bus.subscribe::<BankAccountUpdated>() {
        EventObserver::<_, BankAccountUpdated>::new(app.clone(), rx).spawn("bankaccount_updated");
    }
    if let Ok(rx) = event_bus.subscribe::<AutomaticBackupUpdated>() {
        EventObserver::<_, AutomaticBackupUpdated>::new(app.clone(), rx)
            .spawn("automatic_backup_updated");
    }

    // Register event bus with Tauri state
    app.manage(event_bus.clone());
    tracing::info!(target: BACKEND, "Event bus initialized successfully");

    // Create patient service with database as repository and event bus
    let patient_repository = Arc::new(SqlitePatientRepository::new(db.get_pool().clone()));
    let patient_service = Arc::new(PatientService::new(
        patient_repository.clone(),
        event_bus.clone(),
    ));
    tracing::info!(target: BACKEND, "Patient service created");

    // Create affiliated fund service with database as repository and event bus
    let fund_repository = Arc::new(SqliteFundRepository::new(db.get_pool().clone()));
    let fund_service = Arc::new(FundService::new(fund_repository.clone(), event_bus.clone()));
    tracing::info!(target: BACKEND, "Affiliated fund service created");

    // Create procedure type repository and service
    let procedure_type_repository =
        Arc::new(SqliteProcedureTypeRepository::new(db.get_pool().clone()));
    let procedure_type_service = Arc::new(ProcedureTypeService::new(
        procedure_type_repository.clone(),
        event_bus.clone(),
    ));
    tracing::info!(target: BACKEND, "Procedure type service created");

    // Create context/procedure/ProcedureService with basic CRUD operations
    let procedure_repository = Arc::new(SqliteProcedureRepository::new(db.get_pool().clone()));
    let context_procedure_service = Arc::new(ProcedureService::new(
        procedure_repository.clone(),
        event_bus.clone(),
    ));
    tracing::info!(target: BACKEND, "Context procedure service created");

    // Create ProcedureRefund repository (owned by context/procedure)
    let procedure_refund_repository =
        Arc::new(SqliteProcedureRefundRepository::new(db.get_pool().clone()));
    tracing::info!(target: BACKEND, "Procedure refund repository created");

    // Create bank account repository and service first (needed by bank transfer service)
    let bank_account_repository = Arc::new(SqliteBankAccountRepository::new(db.get_pool().clone()));
    let bank_account_service = Arc::new(BankAccountService::new(
        bank_account_repository.clone(),
        event_bus.clone(),
    ));
    tracing::info!(target: BACKEND, "Bank account service created");

    // Create bank transfer service with database as repository and event bus
    let bank_transfer_repository = Arc::new(SqliteBankEntryRepository::new(db.get_pool().clone()));
    let bank_transfer_service = Arc::new(BankEntryService::new(
        bank_transfer_repository,
        bank_account_repository,
        event_bus.clone(),
    ));
    tracing::info!(target: BACKEND, "Bank transfer service created");

    // Create bank transfer link repository (junction tables)
    let transfer_link_repo = Arc::new(SqliteBankEntryLinkRepository::new(db.get_pool().clone()));

    // Create orchestration service with cross-context dependencies
    let procedure_orchestration_service = Arc::new(ProcedureOrchestrationService {
        context_procedure_service: context_procedure_service.clone(),
        patient_repository: patient_repository.clone(),
        procedure_type_repository: procedure_type_repository.clone(),
        fund_repository: fund_repository.clone(),
        procedure_refund_repository: procedure_refund_repository.clone(),
        patient_service: patient_service.clone(),
        bank_entries: bank_transfer_service.clone(),
        bank_links: transfer_link_repo.clone(),
        tracking: Arc::new(SqlxTransactionManager::new(db.get_pool().clone())),
    });
    tracing::info!(target: BACKEND, "Procedure orchestration service created");

    // Create reconciliation service
    let fund_payment_repository = Arc::new(SqliteFundPaymentRepository::new(db.get_pool().clone()));
    let reconciliation_service = Arc::new(ReconciliationService::new(
        procedure_repository.clone(),
        fund_repository.clone(),
        fund_payment_repository.clone(),
        patient_repository.clone(),
        procedure_refund_repository.clone(),
    ));
    tracing::info!(target: BACKEND, "Reconciliation service created");

    let statement_copy_service = Arc::new(StatementCopyService::new(
        patient_repository.clone(),
        fund_repository.clone(),
    ));

    // Create fund payment service with database as repository and event bus
    let fund_payment_service = Arc::new(FundPaymentService::new(
        fund_payment_repository,
        event_bus.clone(),
    ));
    tracing::info!(target: BACKEND, "Fund payment service created");

    // Create bank statement reconciliation orchestrator
    let label_mapping_repo = Arc::new(SqliteBankFundLabelMappingRepository::new(
        db.get_pool().clone(),
    ));
    // One transaction for all a statement's validation writes (ADR-003, BAS-074)
    let validation_writes = Arc::new(SqlxTransactionManager::new(db.get_pool().clone()));
    let bank_statement_orchestrator = Arc::new(BankStatementOrchestrator::new(
        bank_account_service.clone(),
        fund_service.clone(),
        fund_payment_service.clone(),
        bank_transfer_service.clone(),
        context_procedure_service.clone(),
        label_mapping_repo,
        transfer_link_repo.clone(),
        validation_writes,
    ));
    tracing::info!(target: BACKEND, "Bank statement orchestrator created");

    // Create fund payment reconciliation orchestrator
    let fund_payment_reconciliation_orchestrator =
        Arc::new(FundPaymentReconciliationOrchestrator::new(
            fund_service.clone(),
            context_procedure_service.clone(),
            fund_payment_service.clone(),
            Arc::new(SqlxTransactionManager::new(db.get_pool().clone())),
        ));
    tracing::info!(target: BACKEND, "Fund payment reconciliation orchestrator created");

    // Create fund payment manual-management orchestrator (CRUD from FundPaymentManager page)
    let fund_payment_manual_management_orchestrator =
        Arc::new(FundPaymentManualManagementOrchestrator::new(
            context_procedure_service.clone(),
            fund_service.clone(),
            fund_payment_service.clone(),
            Arc::new(SqlxTransactionManager::new(db.get_pool().clone())),
        ));
    tracing::info!(target: BACKEND, "Fund payment manual-management orchestrator created");

    // Create Excel import orchestrator
    let excel_import_orchestrator = Arc::new(ExcelImportOrchestrator::new(
        patient_service.clone(),
        fund_service.clone(),
        context_procedure_service.clone(),
        procedure_type_service.clone(),
        BlockedMonthReader {
            procedures: context_procedure_service.clone(),
            patients: patient_service.clone(),
            funds: fund_service.clone(),
            payments: fund_payment_service.clone(),
            bank_entries: bank_transfer_service.clone(),
            bank_links: transfer_link_repo.clone(),
            refunds: procedure_refund_repository.clone(),
        },
        Arc::new(SqlxTransactionManager::new(db.get_pool().clone())),
    ));
    tracing::info!(target: BACKEND, "Excel import orchestrator created");

    // Create Excel amount mapping orchestrator
    let amount_mapping_orchestrator = Arc::new(AmountMappingOrchestrator::new(Arc::new(
        SqliteExcelAmountMappingRepository::new(db.get_pool().clone()),
    )));
    tracing::info!(target: BACKEND, "Excel amount mapping orchestrator created");

    // Create bank manual match orchestrator
    let bank_manual_match_orchestrator = Arc::new(BankManualMatchOrchestrator::new(
        bank_transfer_service.clone(),
        transfer_link_repo.clone(),
        fund_payment_service.clone(),
        context_procedure_service.clone(),
        Arc::new(SqlxTransactionManager::new(db.get_pool().clone())),
    ));
    tracing::info!(target: BACKEND, "Bank manual match orchestrator created");

    // Create patient duplicates orchestrator (use_cases/patient_duplicates, PDU).
    // The merge writes patients and procedures in one transaction (ADR-003).
    let patient_duplicates_orchestrator = Arc::new(PatientDuplicatesOrchestrator::new(
        patient_service.clone(),
        context_procedure_service.clone(),
        Arc::new(SqlxTransactionManager::new(db.get_pool().clone())),
    ));

    // Create the deletion orchestrator (use_cases/procedure_orchestration, PRO-280,
    // PRO-290): a type or a fund and the patients' defaults go in one transaction.
    let deletion_orchestrator = Arc::new(DeletionOrchestrator::new(
        procedure_type_service.clone(),
        fund_service.clone(),
        patient_service.clone(),
        Arc::new(SqlxTransactionManager::new(db.get_pool().clone())),
    ));

    // Create overpayment orchestrator (use_cases/overpayment, REF)
    let overpayment_orchestrator = Arc::new(OverpaymentOrchestrator::new(
        context_procedure_service.clone(),
        fund_service.clone(),
        fund_payment_service.clone(),
        bank_transfer_service.clone(),
        bank_account_service.clone(),
        transfer_link_repo.clone(),
        procedure_refund_repository.clone(),
        Arc::new(SqlxTransactionManager::new(db.get_pool().clone())),
    ));
    tracing::info!(target: BACKEND, "Overpayment orchestrator created");

    // Create database backup orchestrator
    // DBB-020 — the opening's automatic backup is made behind the start, which it does not hold.
    let automatic_backup = Arc::new(AutomaticBackupService::new(db.clone(), event_bus.clone()));
    automatic_backup
        .clone()
        .start(|| chrono::Local::now().naive_local())
        .await;
    let db_backup_orchestrator = Arc::new(DbBackupOrchestrator::new(
        db.clone(),
        automatic_backup.clone(),
    ));
    tracing::info!(target: BACKEND, "Database backup orchestrator created");

    let diagnostic_report_orchestrator = Arc::new(DiagnosticReportOrchestrator::new(
        Arc::new(SqliteDatabaseDiagnostics::new(db.get_pool().clone())),
        log_file,
    ));
    tracing::info!(target: BACKEND, "Diagnostic report orchestrator created");

    // Register services with Tauri state management
    app.manage(patient_service);
    app.manage(fund_service);
    app.manage(context_procedure_service);
    app.manage(procedure_orchestration_service);
    app.manage(deletion_orchestrator);
    app.manage(procedure_type_service);
    app.manage(reconciliation_service);
    app.manage(statement_copy_service);
    app.manage(fund_payment_service);
    app.manage(bank_transfer_service);
    app.manage(bank_account_service);
    app.manage(bank_statement_orchestrator);
    app.manage(fund_payment_reconciliation_orchestrator);
    app.manage(fund_payment_manual_management_orchestrator);
    app.manage(excel_import_orchestrator);
    app.manage(amount_mapping_orchestrator);
    app.manage(bank_manual_match_orchestrator);
    app.manage(overpayment_orchestrator);
    app.manage(patient_duplicates_orchestrator);
    app.manage(db_backup_orchestrator);
    app.manage(automatic_backup);
    app.manage(diagnostic_report_orchestrator);
    tracing::info!(target: BACKEND, "Application backend initialized successfully");
}

/// #915 — put the window of the application already running in front of the others,
/// restored when it was minimised.
pub fn bring_window_back<R: tauri::Runtime>(app: &AppHandle<R>) {
    tracing::info!(target: BACKEND, "Opened again: the window is brought back");
    let Some(window) = app.get_webview_window("main") else {
        tracing::warn!(target: BACKEND, "Opened again: no window to bring back");
        return;
    };
    if let Err(e) = window.unminimize().and_then(|()| focus(&window)) {
        tracing::warn!(target: BACKEND, err = ?e, "Opened again: the window did not follow");
    }
}

#[cfg(not(target_os = "linux"))]
fn focus<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) -> tauri::Result<()> {
    window.set_focus()
}

/// On Linux `set_focus` does nothing to a window still known as minimised, and GNOME
/// restores one only when it is presented.
#[cfg(target_os = "linux")]
fn focus<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) -> tauri::Result<()> {
    use gtk::prelude::GtkWindowExt;

    let presented = window.clone();
    window.run_on_main_thread(move || match presented.gtk_window() {
        Ok(gtk_window) => gtk_window.present(),
        Err(e) => {
            tracing::warn!(target: BACKEND, err = ?e, "Opened again: the window did not follow");
        }
    })
}

/// DGR-040, DGR-045 — hold the failure for `get_startup_failure`; no service is built.
fn record_startup_failure<R: tauri::Runtime>(
    app: &AppHandle<R>,
    failure: StartupFailure,
    log_file: Option<PathBuf>,
) {
    tracing::error!(target: BACKEND, stage = ?failure.stage, "Start-up failed");
    app.manage(Arc::new(StartupFailureReport::new(failure, log_file)));
}

#[derive(Debug, Clone)]
struct AppDirectories {
    local_data_dir: PathBuf,
    log_dir: PathBuf,
}

fn create_app_dirs<R: tauri::Runtime>(app: &AppHandle<R>) -> Result<AppDirectories> {
    let path_resolver = app.path();

    let local_data_dir = path_resolver
        .app_local_data_dir()
        .with_context(|| "Failed to get app local data directory")?;
    fs::create_dir_all(&local_data_dir).with_context(|| "Failed to create data directory")?;

    let log_dir = path_resolver
        .app_log_dir()
        .with_context(|| "Failed to get app log directory")?;
    fs::create_dir_all(&log_dir).with_context(|| "Failed to create log directory")?;

    Ok(AppDirectories {
        local_data_dir,
        log_dir,
    })
}

/// Initialize tracing for logging with file output
fn initialize_tracing(log_dir: &std::path::Path) -> anyhow::Result<()> {
    let log_file = log_dir.join("app.log");

    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file)
        .with_context(|| "Failed to open log file.")?;

    tracing_subscriber::registry()
        .with(fmt::layer().with_ansi(false).with_writer(file))
        .with(fmt::layer().with_writer(std::io::stderr))
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("debug")))
        .init();

    tracing::trace!(target: BACKEND, "Logging initialized");
    Ok(())
}
