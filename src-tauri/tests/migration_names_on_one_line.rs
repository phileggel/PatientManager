//! Upgrade test for migration 20261227_names_on_one_line.sql (#1172).

use patient_manager_app::use_cases::fund_payment_report_pdf::{
    generate, ReportGenerationRequest, ReportPdfError, UnreconciledColumns, UnreconciledRow,
    UnreconciledSection,
};
use sqlx::migrate::Migration;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

const VERSION: i64 = 20261227;

fn migrations() -> Vec<Migration> {
    sqlx::migrate!("./migrations").iter().cloned().collect()
}

async fn pool_before_the_migration() -> anyhow::Result<SqlitePool> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    for migration in migrations().iter().filter(|m| m.version < VERSION) {
        sqlx::raw_sql(migration.sql.clone()).execute(&pool).await?;
    }
    Ok(pool)
}

async fn run_the_migration(pool: &SqlitePool) -> anyhow::Result<()> {
    let migrations = migrations();
    let migration =
        (migrations.iter().find(|m| m.version == VERSION)).expect("the migration exists");
    sqlx::raw_sql(migration.sql.clone()).execute(pool).await?;
    Ok(())
}

async fn names(pool: &SqlitePool, query: &'static str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(query).fetch_all(pool).await?)
}

/// The report of a fund's PDF statement with one unreconciled procedure, of this patient.
fn report_naming(patient: &str) -> Result<Vec<u8>, ReportPdfError> {
    let text = |label: &str| label.to_string();
    generate(&ReportGenerationRequest {
        title: text("Rapport"),
        continuation_title: text("Rapport (suite)"),
        header_lines: Vec::new(),
        unreconciled: UnreconciledSection::Rows {
            heading: text("Actes non rapprochés"),
            column_headers: UnreconciledColumns {
                date: text("Date"),
                patient: text("Patient"),
                ssn: text("INS"),
                amount: text("Montant"),
            },
            rows: vec![UnreconciledRow {
                date: text("15/01/2026"),
                patient: patient.to_string(),
                ssn: String::new(),
                amount: text("40,00 €"),
            }],
            total_label: text("Total"),
            total_value: text("40,00 €"),
        },
        correction_section_heading: text("Corrections"),
        correction_groups: Vec::new(),
        left_out_section: None,
        reading_warnings_section: None,
        page_label: text("Page"),
    })
}

/// EXI-S32 — the report refuses the name as it was recorded, and takes it once cleaned.
#[tokio::test]
async fn exi_s32_the_report_opens_once_the_name_is_on_one_line() -> anyhow::Result<()> {
    let pool = pool_before_the_migration().await?;
    let recorded = "Claire\nMartin";
    sqlx::query("INSERT INTO patient (id, is_anonymous, name) VALUES ('a', 0, ?)")
        .bind(recorded)
        .execute(&pool)
        .await?;
    assert!(report_naming(recorded).is_err());

    run_the_migration(&pool).await?;

    let cleaned = names(&pool, "SELECT name FROM patient").await?;
    assert_eq!(cleaned, ["Claire Martin"]);
    assert!(report_naming(&cleaned[0]).is_ok());
    Ok(())
}

/// EXI-086 — each run of control characters becomes one space, as the import does;
/// run again, nothing changes.
#[tokio::test]
async fn exi_086_a_recorded_name_is_put_on_one_line_as_the_import_does() -> anyhow::Result<()> {
    let pool = pool_before_the_migration().await?;
    let recorded = [
        ("a", "Claire\nMartin"),
        ("b", "Claire \r\n\r\n  Martin (code: AB\t12)\n"),
        ("c", " Claire  Martin "),
        ("d", "Claire\u{a0}\u{b}\u{7f}\u{202f}Martin"),
        ("e", "\u{202f}Anne\u{a0}Claire\nMartin\u{a0}"),
    ];
    for (id, name) in recorded {
        sqlx::query("INSERT INTO patient (id, is_anonymous, name) VALUES (?, 0, ?)")
            .bind(id)
            .bind(name)
            .execute(&pool)
            .await?;
        sqlx::query("INSERT INTO fund (id, fund_identifier, name) VALUES (?, ?, ?)")
            .bind(id)
            .bind(id)
            .bind(name)
            .execute(&pool)
            .await?;
    }

    for _ in 0..2 {
        run_the_migration(&pool).await?;

        let expected = [
            "Claire Martin",
            "Claire Martin (code: AB 12)",
            " Claire  Martin ",
            "Claire Martin",
            "Anne\u{a0}Claire Martin",
        ];
        assert_eq!(
            names(&pool, "SELECT name FROM patient ORDER BY id").await?,
            expected
        );
        assert_eq!(
            names(&pool, "SELECT name FROM fund ORDER BY id").await?,
            expected
        );
    }
    Ok(())
}
