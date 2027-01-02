use crate::{
    context::{bank, fund, patient, procedure},
    shared::{import_memory, logger},
    use_cases::{
        bank_manual_match, bank_statement_reconciliation, db_backup, diagnostic_report,
        excel_import, fund_payment_manual_management, fund_payment_reconciliation,
        fund_payment_report_pdf, overpayment, patient_duplicates,
        procedure_orchestration as use_cases_procedure,
    },
};
use specta::datatype::{DataType, Fields};
use specta_typescript::Typescript;
use std::path::Path;
use tauri_specta::{BuilderConfiguration, ErrorHandlingMode, LanguageExt};

/// create the Specta builder for standard and generate_bindings
#[expect(
    clippy::too_many_lines,
    reason = "a list, one line per type and per command"
)]
pub fn create_specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        // A refused command answers its typed error; it does not throw.
        .error_handling(ErrorHandlingMode::Result)
        // Amounts are thousandths in an `i64`, far under what a JavaScript number holds.
        .dangerously_cast_bigints_to_number()
        // One TypeScript type per Rust type, whichever way it crosses.
        .disable_serde_phases()
        .typ::<fund::Fund>()
        .typ::<patient::Patient>()
        .typ::<procedure::Procedure>()
        .typ::<procedure::ProcedureType>()
        .typ::<fund::FundPaymentGroup>()
        .typ::<fund::FundPaymentLine>()
        .typ::<bank::BankEntry>()
        .typ::<bank::BankEntryType>()
        .typ::<bank::BankAccount>()
        .typ::<excel_import::ParseExcelResponse>()
        .typ::<excel_import::ImportExecutionResult>()
        .typ::<import_memory::SaveExcelAmountMappingRequest>()
        .typ::<fund_payment_reconciliation::PdfParseResult>()
        .typ::<fund_payment_reconciliation::ReconciliationResult>()
        .typ::<fund_payment_reconciliation::AnomalyType>()
        .typ::<fund_payment_manual_management::api::FundPaymentGroupEditData>()
        .typ::<fund_payment_reconciliation::FundPaymentGroupCandidate>()
        .typ::<fund_payment_reconciliation::ReconcileAndCandidatesResponse>()
        .typ::<fund_payment_reconciliation::AutoCorrection>()
        .typ::<fund_payment_reconciliation::CreateFundPaymentWithAutoCorrectionsRequest>()
        .typ::<fund_payment_reconciliation::NotFoundCandidate>()
        .typ::<fund_payment_reconciliation::UnreconciledProcedure>()
        .typ::<bank_statement_reconciliation::BankStatementParseResult>()
        .typ::<bank_statement_reconciliation::BankStatementCreditLine>()
        .typ::<import_memory::BankFundLabelMapping>()
        .typ::<bank_statement_reconciliation::BankStatementReconciliation>()
        .typ::<bank_statement_reconciliation::BankStatementLine>()
        .typ::<bank_statement_reconciliation::BankStatementLineStatus>()
        .typ::<bank_statement_reconciliation::BankStatementCandidate>()
        .typ::<bank_statement_reconciliation::BankStatementCorrection>()
        .typ::<bank_statement_reconciliation::FundAssignment>()
        .typ::<bank_manual_match::FundGroupCandidate>()
        .typ::<bank_manual_match::DirectPaymentProcedureCandidate>()
        .typ::<bank_manual_match::FundWireProcedureCandidate>()
        .typ::<bank_manual_match::BankManualMatchResult>()
        .typ::<patient_duplicates::DuplicatePair>()
        .typ::<overpayment::CreateOverpaymentRequest>()
        .typ::<overpayment::CancelOverpaymentRequest>()
        .typ::<overpayment::LinkRefundRequest>()
        .typ::<overpayment::ProcedureRefundInfo>()
        .typ::<fund_payment_report_pdf::ReportGenerationRequest>()
        .typ::<fund_payment_report_pdf::UnreconciledSection>()
        .typ::<fund_payment_report_pdf::UnreconciledColumns>()
        .typ::<fund_payment_report_pdf::UnreconciledRow>()
        .typ::<fund_payment_report_pdf::CorrectionGroup>()
        .typ::<fund_payment_report_pdf::NoteSection>()
        .commands(tauri_specta::collect_commands![
            patient::read_all_patients,
            patient::update_patient,
            fund::add_fund,
            fund::read_all_funds,
            fund::update_fund,
            use_cases_procedure::delete_fund,
            use_cases_procedure::delete_patient,
            use_cases_procedure::add_procedure,
            use_cases_procedure::read_all_procedures,
            use_cases_procedure::get_procedure_statistics,
            use_cases_procedure::get_unpaid_procedures,
            use_cases_procedure::update_procedure,
            use_cases_procedure::update_and_pay_procedure,
            use_cases_procedure::delete_procedure,
            use_cases_procedure::get_created_procedures_by_fund,
            procedure::write_off_procedure,
            procedure::undo_procedure_write_off,
            procedure::get_written_off_procedures,
            procedure::read_yearly_metrics,
            procedure::add_procedure_type,
            procedure::read_all_procedure_types,
            procedure::update_procedure_type,
            use_cases_procedure::delete_procedure_type,
            excel_import::parse_excel_file,
            excel_import::read_excel_amounts_to_map,
            excel_import::read_excel_sheets_to_import,
            excel_import::execute_excel_import,
            excel_import::save_excel_amount_mappings,
            fund_payment_reconciliation::extract_pdf_text,
            fund_payment_reconciliation::parse_pdf_text,
            fund_payment_reconciliation::prepare_statement_copy,
            fund_payment_reconciliation::save_statement_copy,
            fund_payment_reconciliation::discard_statement_copy,
            fund_payment_reconciliation::reconcile_and_create_candidates,
            fund_payment_reconciliation::check_split_into_procedures,
            fund_payment_reconciliation::check_distribution,
            fund_payment_reconciliation::create_fund_payment_with_auto_corrections,
            fund_payment_reconciliation::get_unreconciled_procedures_in_range,
            fund::read_all_fund_payment_groups,
            fund_payment_manual_management::api::delete_fund_payment_group,
            fund_payment_manual_management::api::create_fund_payment_group,
            fund_payment_manual_management::api::update_fund_payment_group_with_procedures,
            fund_payment_manual_management::api::get_fund_payment_group_edit_data,
            fund_payment_manual_management::api::get_fund_payment_group_total_with,
            fund_payment_manual_management::api::get_new_fund_payment_group_total,
            fund_payment_manual_management::api::get_fund_payment_care_periods,
            bank::read_direct_payments,
            bank::create_bank_account,
            bank::read_all_bank_accounts,
            bank::update_bank_account,
            bank::delete_bank_account,
            bank_statement_reconciliation::parse_bank_statement,
            bank_statement_reconciliation::resolve_bank_account_from_iban,
            bank_statement_reconciliation::compute_bank_statement_reconciliation,
            bank_statement_reconciliation::get_bank_line_cover,
            bank_statement_reconciliation::validate_bank_statement_reconciliation,
            bank_statement_reconciliation::list_bank_label_mappings,
            bank_statement_reconciliation::reassign_bank_label_mapping,
            bank_statement_reconciliation::delete_bank_label_mapping,
            bank_manual_match::get_unsettled_fund_groups,
            bank_manual_match::get_all_unsettled_fund_groups,
            bank_manual_match::create_fund_transfer,
            bank_manual_match::get_open_procedures_of_fund,
            bank_manual_match::create_fund_wire_from_procedures,
            bank_manual_match::update_fund_transfer,
            bank_manual_match::delete_fund_transfer,
            bank_manual_match::get_eligible_procedures_for_direct_payment,
            bank_manual_match::get_all_eligible_procedures_for_direct_payment,
            bank_manual_match::create_direct_transfer,
            bank_manual_match::update_direct_transfer,
            bank_manual_match::delete_direct_transfer,
            bank_manual_match::get_fund_wires,
            bank_manual_match::get_transfer_fund_group_ids,
            bank_manual_match::get_transfer_procedure_ids,
            bank_manual_match::get_fund_groups_by_ids,
            bank_manual_match::get_procedures_by_ids,
            bank_manual_match::get_fund_groups_total,
            bank_manual_match::get_procedures_total,
            db_backup::pick_export_file,
            db_backup::export_database,
            db_backup::pick_restore_file,
            db_backup::import_database,
            db_backup::get_automatic_backup,
            db_backup::choose_automatic_backup_folder,
            db_backup::set_automatic_backup,
            db_backup::retry_automatic_backup,
            diagnostic_report::generate_diagnostic_report,
            diagnostic_report::get_startup_failure,
            diagnostic_report::generate_startup_failure_report,
            logger::log_frontend,
            patient_duplicates::add_patient,
            patient_duplicates::choose_recorded_patient,
            patient_duplicates::list_patient_duplicates,
            patient_duplicates::merge_patients,
            patient_duplicates::dismiss_patient_duplicate,
            overpayment::check_overpayment,
            overpayment::create_overpayment,
            overpayment::cancel_overpayment,
            overpayment::get_refund_source,
            overpayment::get_refund_sources,
            overpayment::link_refund,
            overpayment::get_linked_refund,
            overpayment::get_procedure_refund_by_refund_procedure,
            fund_payment_report_pdf::export_and_open_fund_reconciliation_report_pdf,
        ])
    //.events(tauri_specta::collect_events![Event])
}

/// Where the generated bindings go: `src/bindings.ts` at the repository root.
/// Anchored on the crate directory, not the launch directory: the E2E run
/// starts the binary from the repository root.
fn bindings_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/bindings.ts")
}

/// How the bindings are written: the same for `just dev`, `just generate-types` and the test.
struct Bindings;

impl LanguageExt for Bindings {
    type Error = specta_typescript::Error;

    fn export(self, config: &BuilderConfiguration, path: &Path) -> Result<(), Self::Error> {
        let mut config = config.clone();
        config.types.for_each_named_mut(|named| {
            if let Some(ty) = &mut named.ty {
                require_nullable_fields(ty);
            }
        });
        Typescript::default()
            .header(
                "// @ts-nocheck\n/* eslint-disable */\n// Generated by Specta - do not edit manually\n",
            )
            .export(&config, path)
    }
}

/// Keeps an `Option` field required, `T | null`: serde writes its `None` as `null`. Specta
/// makes it optional, since serde also reads a missing key, and the frontend would meet an
/// `undefined` that never comes. A field serde may skip (`skip_serializing_if`) stays optional.
fn require_nullable_fields(ty: &mut DataType) {
    let of_type: Vec<&mut Fields> = match ty {
        DataType::Struct(of) => vec![&mut of.fields],
        DataType::Enum(of) => of.variants.iter_mut().map(|(_, v)| &mut v.fields).collect(),
        _ => vec![],
    };
    for fields in of_type {
        if let Fields::Named(named) = fields {
            for (_, field) in &mut named.fields {
                field.attributes.remove("specta:nullable");
            }
        }
    }
}

/// Writes `src/bindings.ts` from the Rust types.
pub fn export_bindings(
    builder: &tauri_specta::Builder<tauri::Wry>,
) -> Result<(), specta_typescript::Error> {
    builder.export(Bindings, bindings_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bindings_path_is_the_tracked_file_whatever_the_launch_directory() {
        let path = bindings_path();

        assert!(path.is_absolute());
        assert!(path.ends_with("src/bindings.ts"));
        assert!(path.is_file());
    }

    #[test]
    fn test_1007_the_committed_bindings_are_what_the_rust_types_give() {
        let committed = std::fs::read_to_string(bindings_path()).expect("src/bindings.ts");
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("bindings.ts");
        create_specta_builder()
            .export(Bindings, &path)
            .expect("the bindings");
        let fresh = std::fs::read_to_string(&path).expect("the fresh bindings");

        // Not `assert_eq!`: it would print both files whole.
        assert!(
            committed == fresh,
            "src/bindings.ts is not what the Rust types give. Run `just generate-types` and commit it."
        );
    }

    #[test]
    fn test_473_a_field_that_may_be_null_is_never_missing() {
        #[derive(specta::Type)]
        #[expect(dead_code, reason = "only its type is read")]
        struct Held {
            note: Option<String>,
        }
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("bindings.ts");

        tauri_specta::Builder::<tauri::Wry>::new()
            .disable_serde_phases()
            .typ::<Held>()
            .export(Bindings, &path)
            .expect("the bindings");

        let written = std::fs::read_to_string(&path).expect("the bindings");
        assert!(written.contains("note: string | null"), "{written}");
    }
}
