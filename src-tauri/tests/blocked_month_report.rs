//! Integration tests for what the import report says of a blocked month
//! (`docs/spec/core/excel-import.md`, EXI-163 to EXI-167), against an in-memory SQLite
//! database: the month is refused, freed as the report says, then imported.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        bank::{
            BankAccountService, BankEntryService, BankEntryType, SqliteBankAccountRepository,
            SqliteBankEntryLinkRepository, SqliteBankEntryRepository, CHECK_ACCOUNT_ID,
        },
        fund::{
            FundPaymentService, FundService, SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{Patient, PatientRepository, PatientService, SqlitePatientRepository},
        procedure::{
            PaymentMethod, ProcedureRefundRepository, ProcedureService, ProcedureStatus,
            ProcedureTypeService, SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::{
        bank_manual_match::BankManualMatchOrchestrator,
        excel_import::{
            BlockedMonth, BlockedMonthReader, ExcelImportOrchestrator, ExcelPatient,
            ExcelProcedure, ImportExecutionResult, ParseExcelResponse, ParsingIssues,
            ProcedureHold, RefusedSheetReason,
        },
        fund_payment_manual_management::FundPaymentManualManagementOrchestrator,
        overpayment::{CreateOverpaymentRequest, LinkRefundRequest, OverpaymentOrchestrator},
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const VISIT: i64 = 76_800;
const FUND: &str = "CPAM n° 93";

struct Ctx {
    import: ExcelImportOrchestrator,
    refunds: OverpaymentOrchestrator,
    payments: FundPaymentManualManagementOrchestrator,
    wires: BankManualMatchOrchestrator,
    procedures: Arc<ProcedureService>,
    patients: Arc<SqlitePatientRepository>,
    refund_repo: Arc<SqliteProcedureRefundRepository>,
    pool: SqlitePool,
    fund_id: String,
    visit: String,
    account_id: String,
}

fn day(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).expect("a real date")
}

async fn build_ctx() -> anyhow::Result<Ctx> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let bus = Arc::new(EventBus::new());
    let writes = Arc::new(SqlxTransactionManager::new(pool.clone()));
    let fund_repo = Arc::new(SqliteFundRepository::new(pool.clone()));
    let funds = Arc::new(FundService::new(fund_repo, bus.clone()));
    let fund_payments = Arc::new(FundPaymentService::new(
        Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
        bus.clone(),
    ));
    let procedures = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(pool.clone())),
        bus.clone(),
    ));
    let patient_repo = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let patients = Arc::new(PatientService::new(patient_repo.clone(), bus.clone()));
    let type_repo = Arc::new(SqliteProcedureTypeRepository::new(pool.clone()));
    let types = Arc::new(ProcedureTypeService::new(type_repo, bus.clone()));
    let account_repo = Arc::new(SqliteBankAccountRepository::new(pool.clone()));
    let accounts = Arc::new(BankAccountService::new(account_repo.clone(), bus.clone()));
    let entries = Arc::new(BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        account_repo,
        bus.clone(),
    ));
    let links = Arc::new(SqliteBankEntryLinkRepository::new(pool.clone()));
    let refund_repo = Arc::new(SqliteProcedureRefundRepository::new(pool.clone()));

    let fund = funds
        .create_fund("93".to_string(), FUND.to_string())
        .await?;
    let visit = types
        .add_procedure_type("Visite".to_string(), VISIT, None)
        .await?;
    let account = accounts
        .create_account("Compte courant".to_string(), None)
        .await?;

    Ok(Ctx {
        import: ExcelImportOrchestrator::new(
            patients.clone(),
            funds.clone(),
            procedures.clone(),
            types,
            BlockedMonthReader {
                procedures: procedures.clone(),
                patients: patients.clone(),
                funds: funds.clone(),
                payments: fund_payments.clone(),
                bank_entries: entries.clone(),
                bank_links: links.clone(),
                refunds: refund_repo.clone(),
            },
            writes.clone(),
        ),
        refunds: OverpaymentOrchestrator::new(
            procedures.clone(),
            funds.clone(),
            fund_payments.clone(),
            entries.clone(),
            accounts,
            links.clone(),
            refund_repo.clone(),
            writes.clone(),
        ),
        payments: FundPaymentManualManagementOrchestrator::new(
            procedures.clone(),
            funds.clone(),
            fund_payments.clone(),
            writes.clone(),
        ),
        wires: BankManualMatchOrchestrator::new(
            entries,
            links,
            fund_payments,
            procedures.clone(),
            writes,
        ),
        procedures,
        patients: patient_repo,
        refund_repo,
        pool,
        fund_id: fund.id,
        visit: visit.id,
        account_id: account.id,
    })
}

async fn patient(ctx: &Ctx, name: Option<&str>) -> anyhow::Result<String> {
    let patient = Patient::new(name.is_none(), name.map(str::to_string), None)?;
    Ok(ctx.patients.create_patient(patient).await?.id)
}

async fn visit(ctx: &Ctx, patient: &str, on: NaiveDate, amount: i64) -> anyhow::Result<String> {
    let created = ctx.procedures.create_procedure(
        patient.to_string(),
        Some(ctx.fund_id.clone()),
        ctx.visit.clone(),
        on,
        amount,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    );
    Ok(created.await?.id)
}

/// The fund's payment of 27/02/2026 for these procedures, and its wire of 02/03/2026:
/// their ids.
async fn pay(ctx: &Ctx, procedures: Vec<String>) -> anyhow::Result<(String, String)> {
    let payment = ctx
        .payments
        .create_group(ctx.fund_id.clone(), "2026-02-27".to_string(), procedures)
        .await?;
    let wire = ctx
        .wires
        .create_fund_transfer(
            ctx.account_id.clone(),
            "2026-03-02".to_string(),
            vec![payment.id.clone()],
        )
        .await?;
    Ok((payment.id, wire.transfer_id))
}

async fn refund(ctx: &Ctx, source: &str, date: &str) -> anyhow::Result<()> {
    ctx.refunds
        .create_overpayment(CreateOverpaymentRequest {
            source_procedure_id: source.to_string(),
            refund_date: date.to_string(),
            transfer_type: "OutgoingWire".to_string(),
            bank_account_id: ctx.account_id.clone(),
            reason: None,
        })
        .await?;
    Ok(())
}

/// Imports one February row, of 15/02/2026.
async fn import_february(ctx: &Ctx) -> anyhow::Result<ImportExecutionResult> {
    let workbook = ParseExcelResponse {
        patients_listed: true,
        row_ssns: vec![],
        sheets: vec![],
        patients: vec![ExcelPatient {
            temp_id: "tmp-patient".to_string(),
            name: "Lucie EXEMPLE".to_string(),
            ssn: String::new(),
            latest_fund: None,
        }],
        funds: vec![],
        procedures: vec![ExcelProcedure {
            patient_name: "Claire Exemple".to_string(),
            patient_temp_id: "tmp-patient".to_string(),
            fund_temp_id: None,
            procedure_type_tmp_id: "tmp-type".to_string(),
            amount: 45_000,
            procedure_date: "2026-02-15".to_string(),
            sheet_month: "Fév".to_string(),
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
            source_row: 2,
        }],
        total_records: 1,
        parsing_issues: ParsingIssues {
            skipped_rows: vec![],
            missing_sheets: vec![],
            unread_sheets: vec![],
        },
    };
    let mapping = HashMap::from([("tmp-type".to_string(), ctx.visit.clone())]);
    let deletions = HashMap::from([("Fév".to_string(), u32::MAX)]);
    Ok(ctx
        .import
        .execute_import(workbook, mapping, vec!["Fév".to_string()], deletions)
        .await?)
}

/// What the refused import says of February, its only blocked month.
async fn blocked_february(ctx: &Ctx) -> anyhow::Result<BlockedMonth> {
    let mut result = import_february(ctx).await?;
    assert_eq!(result.months_imported, 0);
    assert_eq!(result.refused_sheets.len(), 1);
    assert_eq!(
        result.refused_sheets[0].reason,
        RefusedSheetReason::MonthBlocked
    );
    assert_eq!(result.blocked_months.len(), 1);
    let blocked = result.blocked_months.remove(0);
    assert_eq!(blocked.sheet, "Fév");
    assert_eq!(blocked.month, "2026-02");
    Ok(blocked)
}

/// The sheet replaced the month: its one procedure is February's only one.
async fn assert_february_is_imported(ctx: &Ctx) -> anyhow::Result<()> {
    let result = import_february(ctx).await?;
    assert_eq!(result.months_imported, 1);
    assert!(result.blocked_months.is_empty());
    let all = ctx.procedures.read_all_procedures().await?;
    let (from, to) = (day(2, 1), day(2, 28));
    let february: Vec<_> = all
        .iter()
        .filter(|p| (from..=to).contains(&p.procedure_date))
        .map(|p| (p.procedure_date, p.billed_amount))
        .collect();
    assert_eq!(february, vec![(day(2, 15), 45_000)]);
    Ok(())
}

async fn status(ctx: &Ctx, id: &str) -> anyhow::Result<ProcedureStatus> {
    let found = ctx.procedures.read_procedure(id).await?;
    Ok(found.expect("the procedure is stored").payment_status)
}

fn wire(amount: i64) -> ProcedureHold {
    ProcedureHold::BankEntry {
        date: day(3, 2),
        amount,
        entry_type: BankEntryType::FundWire,
    }
}

fn payment(amount: i64, other_month_procedures: u32) -> ProcedureHold {
    ProcedureHold::FundPayment {
        date: day(2, 27),
        amount,
        fund_name: Some(FUND.to_string()),
        other_month_procedures,
    }
}

/// EXI-S5 — The report names the wire, then the payment; undone, the sheet goes in.
#[tokio::test]
async fn exi_s5_a_blocked_month_is_freed_then_imported() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, Some("Claire EXEMPLE")).await?;
    let held = visit(&ctx, &claire, day(2, 3), VISIT).await?;
    let mut paid = vec![held.clone()];
    for january in 5..10 {
        paid.push(visit(&ctx, &claire, day(1, january), VISIT).await?);
    }
    let (payment_id, wire_id) = pay(&ctx, paid.clone()).await?;

    let blocked = blocked_february(&ctx).await?;

    assert_eq!(blocked.procedures.len(), 1);
    let named = &blocked.procedures[0];
    assert_eq!(named.procedure_id, held);
    assert_eq!(named.procedure_date, day(2, 3));
    assert_eq!(named.patient_name.as_deref(), Some("Claire EXEMPLE"));
    assert_eq!(named.billed_amount, VISIT);
    assert_eq!(named.payment_status, ProcedureStatus::FundPaid);
    assert_eq!(named.holds, vec![wire(6 * VISIT), payment(6 * VISIT, 5)]);

    ctx.wires.delete_fund_transfer(wire_id).await?;
    ctx.payments.delete_group_with_cleanup(&payment_id).await?;
    assert_february_is_imported(&ctx).await?;
    for other in &paid[1..] {
        assert_eq!(status(&ctx, other).await?, ProcedureStatus::Created);
    }
    Ok(())
}

/// EXI-S6 — Another patient's refund keeps the payment: it is named first.
#[tokio::test]
async fn exi_s6_another_patients_refund_holds_the_month() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, Some("Claire EXEMPLE")).await?;
    let ines = patient(&ctx, Some("Inès EXEMPLE")).await?;
    let held = visit(&ctx, &claire, day(2, 3), VISIT).await?;
    let refunded = visit(&ctx, &ines, day(1, 20), 60_000).await?;
    let (payment_id, wire_id) = pay(&ctx, vec![held, refunded.clone()]).await?;
    refund(&ctx, &refunded, "2026-03-20").await?;

    let blocked = blocked_february(&ctx).await?;

    assert_eq!(blocked.procedures.len(), 1);
    assert_eq!(
        blocked.procedures[0].holds,
        vec![
            ProcedureHold::OtherRefund {
                date: day(3, 20),
                amount: -60_000,
                patient_name: Some("Inès EXEMPLE".to_string()),
            },
            wire(VISIT + 60_000),
            payment(VISIT + 60_000, 1),
        ]
    );

    ctx.refunds.cancel_overpayment(&refunded).await?;
    ctx.wires.delete_fund_transfer(wire_id).await?;
    ctx.payments.delete_group_with_cleanup(&payment_id).await?;
    assert_february_is_imported(&ctx).await?;
    assert_eq!(status(&ctx, &refunded).await?, ProcedureStatus::Created);
    let record = ctx.refund_repo.find_by_source_procedure_id(&refunded);
    assert!(record.await?.is_none());
    Ok(())
}

/// EXI-164 — Its own refund comes before the bank entry and the payment; EXI-165 — the
/// refund's procedure is given with that refund only.
#[tokio::test]
async fn exi_164_165_an_overpaid_procedure_and_its_refund_name_the_refund_first(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, Some("Claire EXEMPLE")).await?;
    let held = visit(&ctx, &claire, day(2, 3), VISIT).await?;
    let payment = ctx
        .payments
        .create_group(
            ctx.fund_id.clone(),
            "2026-02-05".to_string(),
            vec![held.clone()],
        )
        .await?;
    ctx.wires
        .create_fund_transfer(
            ctx.account_id.clone(),
            "2026-02-10".to_string(),
            vec![payment.id],
        )
        .await?;
    refund(&ctx, &held, "2026-02-28").await?;

    let blocked = blocked_february(&ctx).await?;

    let own_refund = ProcedureHold::Refund {
        date: day(2, 28),
        amount: -VISIT,
    };
    assert_eq!(blocked.procedures.len(), 2);
    let [source, refund] = &blocked.procedures[..] else {
        anyhow::bail!("two procedures");
    };
    assert_eq!(source.procedure_id, held);
    assert_eq!(
        source.holds,
        vec![
            own_refund.clone(),
            ProcedureHold::BankEntry {
                date: day(2, 10),
                amount: VISIT,
                entry_type: BankEntryType::FundWire,
            },
            ProcedureHold::FundPayment {
                date: day(2, 5),
                amount: VISIT,
                fund_name: Some(FUND.to_string()),
                other_month_procedures: 0,
            },
        ]
    );
    assert_eq!(refund.payment_status, ProcedureStatus::OverpaymentRefund);
    assert_eq!(refund.holds, vec![own_refund]);
    Ok(())
}

/// EXI-166 — Two refunds of other procedures: the earliest first.
#[tokio::test]
async fn exi_166_the_earliest_refund_of_the_payment_comes_first() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, Some("Claire EXEMPLE")).await?;
    let held = visit(&ctx, &claire, day(2, 3), VISIT).await?;
    let late = visit(&ctx, &claire, day(1, 20), 60_000).await?;
    let early = visit(&ctx, &claire, day(1, 21), 50_000).await?;
    pay(&ctx, vec![held, late.clone(), early.clone()]).await?;
    refund(&ctx, &late, "2026-04-02").await?;
    refund(&ctx, &early, "2026-03-20").await?;

    let blocked = blocked_february(&ctx).await?;

    let refunds: Vec<(NaiveDate, i64)> = blocked.procedures[0]
        .holds
        .iter()
        .filter_map(|hold| match hold {
            ProcedureHold::OtherRefund { date, amount, .. } => Some((*date, *amount)),
            _ => None,
        })
        .collect();
    assert_eq!(refunds, vec![(day(3, 20), -50_000), (day(4, 2), -60_000)]);
    Ok(())
}

/// EXI-166 — A negative line linked to a procedure of another payment keeps its own
/// payment too (REF-257); EXI-164 — the line names that refund, the wire, the payment.
#[tokio::test]
async fn exi_164_166_a_linked_refund_is_named_on_its_line_and_on_the_others() -> anyhow::Result<()>
{
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, Some("Claire EXEMPLE")).await?;
    let ines = patient(&ctx, Some("Inès EXEMPLE")).await?;
    let source = visit(&ctx, &ines, day(1, 20), 60_000).await?;
    pay(&ctx, vec![source.clone()]).await?;
    let held = visit(&ctx, &claire, day(2, 3), VISIT).await?;
    let line = visit(&ctx, &ines, day(2, 4), -60_000).await?;
    pay(&ctx, vec![held.clone(), line.clone()]).await?;
    ctx.refunds
        .link_refund(LinkRefundRequest {
            source_procedure_id: source,
            refund_procedure_id: line.clone(),
        })
        .await?;

    let blocked = blocked_february(&ctx).await?;

    let [on_held, on_line] = &blocked.procedures[..] else {
        anyhow::bail!("two procedures");
    };
    let total = VISIT - 60_000;
    assert_eq!(on_held.procedure_id, held);
    assert_eq!(
        on_held.holds,
        vec![
            ProcedureHold::OtherRefund {
                date: day(2, 27),
                amount: -60_000,
                patient_name: Some("Inès EXEMPLE".to_string()),
            },
            wire(total),
            payment(total, 0),
        ]
    );
    assert_eq!(on_line.procedure_id, line);
    assert_eq!(
        on_line.holds,
        vec![
            ProcedureHold::Refund {
                date: day(2, 27),
                amount: -60_000,
            },
            wire(total),
            payment(total, 0),
        ]
    );
    Ok(())
}

/// EXI-164 — The whole order: another procedure's refund, its own, its write-off, the
/// wire, then the payment.
#[tokio::test]
async fn exi_164_everything_that_holds_a_procedure_comes_in_the_order_to_undo() -> anyhow::Result<()>
{
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, Some("Claire EXEMPLE")).await?;
    let held = visit(&ctx, &claire, day(2, 3), VISIT).await?;
    let other = visit(&ctx, &claire, day(1, 20), 60_000).await?;
    pay(&ctx, vec![held.clone(), other.clone()]).await?;
    refund(&ctx, &held, "2026-03-10").await?;
    refund(&ctx, &other, "2026-03-20").await?;
    // PRO-343B — a payment in part keeps the write-off: stored as it would be.
    sqlx::query(r#"UPDATE "procedure" SET written_off_on = '2026-04-30' WHERE id = ?"#)
        .bind(&held)
        .execute(&ctx.pool)
        .await?;

    let blocked = blocked_february(&ctx).await?;

    assert_eq!(
        blocked.procedures[0].holds,
        vec![
            ProcedureHold::OtherRefund {
                date: day(3, 20),
                amount: -60_000,
                patient_name: Some("Claire EXEMPLE".to_string()),
            },
            ProcedureHold::Refund {
                date: day(3, 10),
                amount: -VISIT,
            },
            ProcedureHold::WriteOff { date: day(4, 30) },
            wire(VISIT + 60_000),
            payment(VISIT + 60_000, 1),
        ]
    );
    Ok(())
}

/// EXI-164 — A status that blocks while nothing holds the procedure, which only an earlier
/// version could leave (PRO-250), gives nothing to undo.
#[tokio::test]
async fn exi_164_a_procedure_blocked_by_its_status_alone_has_nothing_to_undo() -> anyhow::Result<()>
{
    let ctx = build_ctx().await?;
    let hugo = patient(&ctx, Some("Hugo EXEMPLE")).await?;
    let id = visit(&ctx, &hugo, day(2, 10), VISIT).await?;
    sqlx::query(r#"UPDATE "procedure" SET payment_status = 'DIRECTLY_PAYED' WHERE id = ?"#)
        .bind(&id)
        .execute(&ctx.pool)
        .await?;

    let blocked = blocked_february(&ctx).await?;

    assert_eq!(blocked.procedures.len(), 1);
    assert_eq!(blocked.procedures[0].procedure_id, id);
    assert!(blocked.procedures[0].holds.is_empty());
    Ok(())
}

/// EXI-163 — Sorted by date, then by patient, one with no name last, then by amount;
/// EXI-164 — a write-off has its date, a direct payment its type.
#[tokio::test]
async fn exi_163_164_the_blocking_procedures_are_sorted_each_with_what_holds_it(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let nameless = patient(&ctx, None).await?;
    let hugo = patient(&ctx, Some("hugo EXEMPLE")).await?;
    let claire = patient(&ctx, Some("Claire EXEMPLE")).await?;
    let mut expected = vec![
        visit(&ctx, &nameless, day(2, 10), 30_000).await?,
        visit(&ctx, &hugo, day(2, 10), 60_000).await?,
        visit(&ctx, &hugo, day(2, 10), 45_000).await?,
        visit(&ctx, &claire, day(2, 10), 70_000).await?,
        visit(&ctx, &nameless, day(2, 4), 80_000).await?,
    ];
    expected.reverse();
    for id in &expected[1..] {
        ctx.procedures.write_off_procedure(id, day(4, 30)).await?;
    }
    ctx.wires
        .create_direct_transfer(
            CHECK_ACCOUNT_ID.to_string(),
            "2026-02-05".to_string(),
            BankEntryType::PatientCheck,
            vec![expected[0].clone()],
        )
        .await?;

    let blocked = blocked_february(&ctx).await?;

    let named: Vec<&str> = blocked
        .procedures
        .iter()
        .map(|p| p.procedure_id.as_str())
        .collect();
    assert_eq!(named, expected);
    assert_eq!(
        blocked.procedures[0].holds,
        vec![ProcedureHold::BankEntry {
            date: day(2, 5),
            amount: 80_000,
            entry_type: BankEntryType::PatientCheck,
        }]
    );
    let write_off = ProcedureHold::WriteOff { date: day(4, 30) };
    assert_eq!(blocked.procedures[1].holds, vec![write_off]);
    Ok(())
}
