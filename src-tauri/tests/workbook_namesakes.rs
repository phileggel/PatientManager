#![cfg(feature = "dev-fixtures")]
//! Whose the rows of a workbook are when several patients can have one name
//! (`docs/spec/core/excel-import.md`, EXI-031 to EXI-035, EXI-080 to EXI-084), from the
//! workbook's file to an in-memory SQLite database.

use std::collections::HashMap;
use std::sync::Arc;

use patient_manager_app::context::procedure::{ProcedureService, SqliteProcedureRepository};
use patient_manager_app::shared::{event_bus::EventBus, uow::SqlxTransactionManager};
use patient_manager_app::use_cases::excel_import::{
    ExcelParserService, ImportExecutionResult, ParseExcelResponse, SkipReason,
};
use patient_manager_app::use_cases::patient_duplicates::PatientDuplicatesOrchestrator;

#[path = "common/excel_import.rs"]
mod excel_import;
use excel_import::{build_ctx, import_sheets, Ctx};

/// Four SSNs of nobody.
const A: &str = "2000000000001";
const B: &str = "2000000000002";
const C: &str = "2000000000003";
const D: &str = "2000000000004";

/// A name, and an SSN or an empty text.
type Person = (&'static str, &'static str);

/// A monthly row: its `CODE`, its name.
type Row = (&'static str, &'static str);

/// A workbook with this `Patiente` sheet, or none, and these monthly sheets, each row on
/// the day of the month of its place, read back from its file.
async fn workbook(
    listed: Option<&[Person]>,
    months: &[(&str, u32, &[Row])],
) -> anyhow::Result<ParseExcelResponse> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    if let Some(listed) = listed {
        let sheet = workbook.add_worksheet().set_name("Patiente")?;
        for (line, (name, ssn)) in (0..).zip(listed) {
            for (column, cell) in (0..).zip([*name, "-", *ssn, "-"]) {
                sheet.write_string(line, column, cell)?;
            }
        }
    }
    for (name, number, rows) in months {
        let month = workbook.add_worksheet().set_name(*name)?;
        let header = [
            "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
        ];
        for (column, label) in (0..).zip(header) {
            month.write_string(0, column, label)?;
        }
        for (line, (code, name)) in (1..).zip(*rows) {
            let date = format!("{line:02}/{number:02}/2026");
            for (column, cell) in (0..).zip([*code, name, "", "", "", "50", &date]) {
                month.write_string(line, column, cell)?;
            }
        }
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("paul.xlsx");
    workbook.save(&path)?;
    Ok(ExcelParserService::parse_excel(&path).await?.into())
}

async fn record(ctx: &Ctx, patients: &[Person]) -> anyhow::Result<()> {
    for (name, ssn) in patients {
        let ssn = (!ssn.is_empty()).then(|| ssn.to_string());
        ctx.patients
            .create_patient(Some(name.to_string()), ssn)
            .await?;
    }
    Ok(())
}

async fn import_january(
    ctx: &Ctx,
    listed: Option<&[Person]>,
    rows: &[Row],
) -> anyhow::Result<ImportExecutionResult> {
    let parsed = workbook(listed, &[("Jan", 1, rows)]).await?;
    import_sheets(ctx, parsed, &["Jan"]).await
}

/// The procedures of a month, in the order of the rows: the row's number in the sheet,
/// and its patient as `name/SSN`.
async fn rows_of(ctx: &Ctx, month: &str) -> anyhow::Result<Vec<(u32, String)>> {
    Ok(sqlx::query_as(
        "SELECT CAST(substr(p.procedure_date, 9) AS INTEGER) + 1, \
         c.name || '/' || COALESCE(c.ssn, '') \
         FROM \"procedure\" p JOIN patient c ON c.id = p.patient_id \
         WHERE p.procedure_date LIKE $1 || '%' ORDER BY p.procedure_date",
    )
    .bind(month)
    .fetch_all(&ctx.pool)
    .await?)
}

/// Every recorded patient, as `name/SSN`, in alphabetical order.
async fn recorded(ctx: &Ctx) -> anyhow::Result<Vec<String>> {
    Ok(
        sqlx::query_scalar("SELECT name || '/' || COALESCE(ssn, '') FROM patient ORDER BY 1")
            .fetch_all(&ctx.pool)
            .await?,
    )
}

/// The rows left out of the import, each with why.
fn left_out(result: &ImportExecutionResult) -> Vec<(u32, SkipReason)> {
    (result.skipped_rows.iter())
        .map(|row| (row.row_number, row.reason.clone()))
        .collect()
}

fn shared(name: &str) -> SkipReason {
    SkipReason::NameShared {
        name: name.to_string(),
    }
}

fn not_on_record(name: &str) -> SkipReason {
    SkipReason::SsnNotOnRecord {
        name: name.to_string(),
    }
}

/// `count` rows of a patient the workbook lists with the SSN `D`.
fn others(count: usize) -> Vec<Row> {
    vec![(D, "Paula"); count]
}

const PAULA: Person = ("Paula", D);

/// EXI-S18, EXI-033 — two recorded patients have the row's name: neither gets it.
#[tokio::test]
async fn exi_s18_a_row_two_recorded_patients_can_be_is_reported() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, &[("Claire", A), ("Claire", B), PAULA]).await?;
    let mut january = others(13);
    january.push((A, "Claire"));
    import_january(&ctx, None, &january).await?;
    assert_eq!(rows_of(&ctx, "2026-01").await?.len(), 14);

    january[13].0 = "";
    let listed = [("Claire", ""), PAULA];
    let result = import_january(&ctx, Some(&listed), &january).await?;

    assert_eq!(left_out(&result), [(15, shared("Claire"))]);
    let kept = rows_of(&ctx, "2026-01").await?;
    assert_eq!(kept.len(), 13);
    assert!(kept.iter().all(|(_, patient)| patient.starts_with("Paula")));
    assert_eq!(recorded(&ctx).await?.len(), 3);
    // EXI-084 — nobody is chosen for Claire: she is in neither count.
    assert_eq!((result.patients_created, result.patients_reused), (0, 1));

    // Paul types her SSN in the row, then imports the sheet again.
    january[13].0 = A;
    let result = import_january(&ctx, Some(&listed), &january).await?;
    assert_eq!(left_out(&result), []);
    let kept = rows_of(&ctx, "2026-01").await?;
    assert_eq!(kept.len(), 14);
    assert_eq!(kept.last(), Some(&(15, format!("Claire/{A}"))));
    Ok(())
}

/// EXI-290 — a row whose patient cannot be told is reported for it, not for its amount,
/// which has no mapping either.
#[tokio::test]
async fn exi_290_the_patient_comes_before_the_amount() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, &[("Léa", A), ("Léa", B), ("Emma", C)]).await?;
    let rows = [("", "Léa"), (D, "Emma")];
    let listed = [("Léa", ""), ("Emma", "")];
    let parsed = workbook(Some(&listed), &[("Jan", 1, &rows)]).await?;

    let sheets = vec!["Jan".to_string()];
    let result = (ctx
        .import
        .execute_import(parsed, HashMap::new(), sheets, HashMap::new()))
    .await?;

    let reported = [(2, shared("Léa")), (3, not_on_record("Emma"))];
    assert_eq!(left_out(&result), reported);
    Ok(())
}

/// EXI-S19, EXI-033 — the only recorded patient of the name has an SSN the workbook lacks.
#[tokio::test]
async fn exi_s19_a_patient_a_statement_gave_an_ssn_keeps_her_rows() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let listed = [("Inès", "")];
    let january: &[Row] = &[("", "Inès")];
    import_january(&ctx, Some(&listed), january).await?;
    sqlx::query("UPDATE patient SET ssn = $1")
        .bind(A)
        .execute(&ctx.pool)
        .await?;

    let months = [("Jan", 1, january), ("Fév", 2, january)];
    let parsed = workbook(Some(&listed), &months).await?;
    let result = import_sheets(&ctx, parsed, &["Fév"]).await?;

    assert_eq!(left_out(&result), []);
    let ines = format!("Inès/{A}");
    assert_eq!(rows_of(&ctx, "2026-02").await?, [(2, ines.clone())]);
    assert_eq!(recorded(&ctx).await?, [ines]);
    Ok(())
}

/// EXI-S20, EXI-034 — the patient listed without an SSN beside another is one more person.
#[tokio::test]
async fn exi_s20_a_row_two_listed_patients_can_be_is_reported() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, &[("Julie", A)]).await?;

    let listed = [("Julie", A), ("Julie", "")];
    let result = import_january(&ctx, Some(&listed), &[(A, "Julie"), ("", "Julie")]).await?;

    assert_eq!(left_out(&result), [(3, shared("Julie"))]);
    let julie = format!("Julie/{A}");
    assert_eq!(rows_of(&ctx, "2026-01").await?, [(2, julie)]);
    Ok(())
}

/// EXI-S21, EXI-083 — the only recorded patient of the name holds another SSN.
#[tokio::test]
async fn exi_s21_a_row_whose_ssn_is_not_the_records_is_reported() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, &[("Emma", A), PAULA]).await?;
    import_january(&ctx, None, &others(14)).await?;
    let mut january = others(13);
    january.push((B, "Emma"));

    let result = import_january(&ctx, Some(&[("Emma", ""), PAULA]), &january).await?;

    assert_eq!(left_out(&result), [(15, not_on_record("Emma"))]);
    let kept = rows_of(&ctx, "2026-01").await?;
    assert_eq!(kept.len(), 13);
    assert!(kept.iter().all(|(_, patient)| patient.starts_with("Paula")));
    assert_eq!(result.procedures_deleted, 14);
    Ok(())
}

/// EXI-S22, EXI-035 — without a `Patiente` sheet, the rows and the records say who a name is.
#[tokio::test]
async fn exi_s22_a_workbook_without_patients_sheet_tells_its_persons_apart() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, &[("Léa", A), ("Léa", B), ("Zoé", C)]).await?;

    let january = [(A, "Léa"), ("", "Léa"), (C, "Zoé"), ("", "Zoé")];
    let result = import_january(&ctx, None, &january).await?;

    assert_eq!(left_out(&result), [(3, shared("Léa"))]);
    let (lea, zoe) = (format!("Léa/{A}"), format!("Zoé/{C}"));
    let expected = [(2, lea), (4, zoe.clone()), (5, zoe)];
    assert_eq!(rows_of(&ctx, "2026-01").await?, expected);
    assert_eq!(recorded(&ctx).await?.len(), 3);
    Ok(())
}

/// EXI-S23, EXI-083 — two SSNs nobody holds cannot both be the recorded patient's.
#[tokio::test]
async fn exi_s23_two_unknown_ssns_of_one_name_are_both_reported() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, &[("Rose", "")]).await?;

    let january = [(A, "Rose"), (B, "Rose")];
    let result = import_january(&ctx, Some(&[("Rose", "")]), &january).await?;

    let reported = [(2, not_on_record("Rose")), (3, not_on_record("Rose"))];
    assert_eq!(left_out(&result), reported);
    assert_eq!(rows_of(&ctx, "2026-01").await?, []);
    Ok(())
}

/// EXI-S24, EXI-034 — the row's unknown SSN is the created patient's, not one more person.
#[tokio::test]
async fn exi_s24_the_same_workbook_imported_twice_gives_the_same() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let january = [(A, "Alice"), ("", "Alice")];
    for (created, reused) in [(1, 0), (0, 1)] {
        let result = import_january(&ctx, Some(&[("Alice", "")]), &january).await?;

        assert_eq!(left_out(&result), []);
        let counted = (result.patients_created, result.patients_reused);
        assert_eq!(counted, (created, reused));
        let alice = "Alice/".to_string();
        let expected = [(2, alice.clone()), (3, alice.clone())];
        assert_eq!(rows_of(&ctx, "2026-01").await?, expected);
        assert_eq!(recorded(&ctx).await?, [alice]);
    }
    Ok(())
}

/// One January sheet, imported once.
struct Case {
    rule: &'static str,
    recorded: &'static [Person],
    listed: Option<&'static [Person]>,
    rows: &'static [Row],
    /// The rows imported, each with its patient.
    imported: &'static [(u32, &'static str)],
    left_out: Vec<(u32, SkipReason)>,
    /// How many patients are recorded after.
    patients: usize,
}

async fn check(case: Case) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, case.recorded).await?;
    // The second import finds what the first one recorded, and answers the same.
    for time in ["first", "second"] {
        let result = import_january(&ctx, case.listed, case.rows).await?;
        let rule = format!("{}, {time} import", case.rule);
        assert_eq!(left_out(&result), case.left_out, "{rule}");
        let imported = rows_of(&ctx, "2026-01").await?;
        let imported: Vec<_> = imported.iter().map(|(n, p)| (*n, p.as_str())).collect();
        assert_eq!(imported, case.imported, "{rule}");
        assert_eq!(recorded(&ctx).await?.len(), case.patients, "{rule}");
    }
    Ok(())
}

/// EXI-082 — the SSN's holder gets the row whatever the record's name, and the workbook's
/// patient is created only for another row.
#[tokio::test]
async fn exi_082_a_row_goes_to_the_record_of_its_ssn() -> anyhow::Result<()> {
    check(Case {
        rule: "alone",
        recorded: &[("Anne Martin", A)],
        listed: Some(&[("Anne", "")]),
        rows: &[(A, "Anne"), ("", "Anne")],
        imported: &[
            (2, "Anne Martin/2000000000001"),
            (3, "Anne Martin/2000000000001"),
        ],
        left_out: vec![],
        patients: 1,
    })
    .await?;
    check(Case {
        rule: "the holder is listed too, not recorded",
        recorded: &[],
        listed: Some(&[("Anne Martin", A), ("Anne", "")]),
        rows: &[(A, "Anne"), ("", "Anne")],
        imported: &[
            (2, "Anne Martin/2000000000001"),
            (3, "Anne Martin/2000000000001"),
        ],
        left_out: vec![],
        patients: 1,
    })
    .await?;
    check(Case {
        rule: "with a row of an unknown SSN",
        recorded: &[("Anne Martin", A)],
        listed: Some(&[("Anne", "")]),
        rows: &[(A, "Anne"), (B, "Anne"), ("", "Anne")],
        imported: &[(2, "Anne Martin/2000000000001"), (3, "Anne/")],
        left_out: vec![(4, shared("Anne"))],
        patients: 2,
    })
    .await
}

/// EXI-083 — an SSN nobody holds is the recorded patient's when that one has none, and
/// nobody's when several have the name.
#[tokio::test]
async fn exi_083_an_unknown_ssn_goes_to_the_only_record_without_one() -> anyhow::Result<()> {
    check(Case {
        rule: "one record without an SSN",
        recorded: &[("Rose", "")],
        listed: Some(&[("Rose", "")]),
        rows: &[(A, "rose "), ("", "ROSE")],
        imported: &[(2, "Rose/"), (3, "Rose/")],
        left_out: vec![],
        patients: 1,
    })
    .await?;
    check(Case {
        rule: "several records",
        recorded: &[("Rose", ""), ("Rose", B)],
        listed: Some(&[("Rose", "")]),
        rows: &[(A, "Rose")],
        imported: &[],
        left_out: vec![(2, not_on_record("Rose"))],
        patients: 2,
    })
    .await
}

/// EXI-034 — a patient kept as `"{name} (code: …)"` is one person of the name, counted
/// once when the workbook and the records have it; EXI-031 — a row with that code is theirs.
#[tokio::test]
async fn exi_034_a_patient_kept_with_a_code_is_one_person_of_the_name() -> anyhow::Result<()> {
    check(Case {
        rule: "recorded and in the rows",
        recorded: &[("Nora (code: 12)", "")],
        listed: None,
        rows: &[("12", "Nora"), ("", "Nora")],
        imported: &[(2, "Nora (code: 12)/"), (3, "Nora (code: 12)/")],
        left_out: vec![],
        patients: 1,
    })
    .await?;
    check(Case {
        rule: "in the rows only",
        recorded: &[],
        listed: None,
        rows: &[("12", "Nora"), ("", "Nora")],
        imported: &[(2, "Nora (code: 12)/"), (3, "Nora (code: 12)/")],
        left_out: vec![],
        patients: 1,
    })
    .await?;
    check(Case {
        rule: "beside a patient without a code",
        recorded: &[],
        listed: Some(&[("Nora", ""), ("Nora", "12")]),
        rows: &[("12", "Nora"), ("", "Nora")],
        imported: &[(2, "Nora (code: 12)/")],
        left_out: vec![(3, shared("Nora"))],
        patients: 2,
    })
    .await?;
    check(Case {
        rule: "recorded, the workbook lists the name alone",
        recorded: &[("Nora (code: 12)", "")],
        listed: Some(&[("Nora", "")]),
        rows: &[("", "Nora")],
        imported: &[(2, "Nora (code: 12)/")],
        left_out: vec![],
        patients: 1,
    })
    .await
}

/// EXI-080, EXI-084 — a listed patient whose name is one recorded person's only is neither
/// created nor counted, whether or not a row names them.
#[tokio::test]
async fn exi_080_a_name_only_one_other_person_can_be_creates_nobody() -> anyhow::Result<()> {
    let with_row: &[Row] = &[(D, "Paula"), ("", "Nora")];
    let without_row: &[Row] = &[(D, "Paula")];
    for rows in [with_row, without_row] {
        let ctx = build_ctx().await?;
        record(&ctx, &[("Nora (code: 12)", ""), PAULA]).await?;

        let result = import_january(&ctx, Some(&[("Nora", ""), PAULA]), rows).await?;

        let counted = (result.patients_created, result.patients_reused);
        assert_eq!(counted, (0, 1), "Paula alone");
        assert_eq!(result.procedures_created as usize, rows.len());
        assert_eq!(recorded(&ctx).await?.len(), 2);
    }
    Ok(())
}

/// EXI-035 — a name's rows without a code are the only holder's of an SSN of the rows, a
/// new patient's when nobody has the name.
#[tokio::test]
async fn exi_035_a_name_of_the_rows_is_created_only_when_nobody_has_it() -> anyhow::Result<()> {
    check(Case {
        rule: "one SSN, recorded by the import",
        recorded: &[],
        listed: None,
        rows: &[(A, "Zoé"), ("", "ZOÉ")],
        imported: &[(2, "Zoé/2000000000001"), (3, "Zoé/2000000000001")],
        left_out: vec![],
        patients: 1,
    })
    .await?;
    check(Case {
        rule: "nobody",
        recorded: &[],
        listed: None,
        rows: &[("#N/A", "Zoé"), ("", "Zoé")],
        imported: &[(2, "Zoé/"), (3, "Zoé/")],
        left_out: vec![],
        patients: 1,
    })
    .await?;
    check(Case {
        rule: "two SSNs",
        recorded: &[],
        listed: None,
        rows: &[(A, "Zoé"), (B, "Zoé"), ("", "Zoé")],
        imported: &[(2, "Zoé/2000000000001"), (3, "Zoé/2000000000002")],
        left_out: vec![(4, shared("Zoé"))],
        patients: 2,
    })
    .await
}

/// EXI-034 — the SSN of a row counts when its sheet is not selected.
#[tokio::test]
async fn exi_034_a_row_of_an_unselected_sheet_counts() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, &[("Léa", A)]).await?;
    let january: &[Row] = &[("", "Léa")];
    let february: &[Row] = &[(B, "Léa")];
    let parsed = workbook(
        Some(&[("Léa", "")]),
        &[("Jan", 1, january), ("Fév", 2, february)],
    )
    .await?;

    let result = import_sheets(&ctx, parsed, &["Jan"]).await?;

    assert_eq!(left_out(&result), [(2, shared("Léa"))]);
    Ok(())
}

/// EXI-080 — a patient listed without an SSN whose name several records have is not created.
#[tokio::test]
async fn exi_080_a_name_several_records_have_creates_nobody() -> anyhow::Result<()> {
    check(Case {
        rule: "two records without an SSN",
        recorded: &[("Élodie", ""), ("élodie", "")],
        listed: Some(&[("ÉLODIE", "")]),
        rows: &[("", "Élodie")],
        imported: &[],
        left_out: vec![(2, shared("ÉLODIE"))],
        patients: 2,
    })
    .await
}

/// EXI-S31 — a line break typed in a cell, in the patients sheet and in a monthly one.
#[tokio::test]
async fn exi_s31_a_name_typed_on_two_lines_is_recorded_on_one() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;

    let listed = [("Claire\nMartin", "")];
    import_january(&ctx, Some(&listed), &[("", "Claire\r\nMartin")]).await?;

    assert_eq!(recorded(&ctx).await?, ["Claire Martin/"]);
    assert_eq!(
        rows_of(&ctx, "2026-01").await?,
        [(2, "Claire Martin/".to_string())]
    );
    Ok(())
}

/// EXI-085, EXI-030C — a workbook without a patients sheet, its code on two lines too.
#[tokio::test]
async fn exi_085_a_line_break_in_a_monthly_name_or_code_is_imported_as_a_space(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;

    import_january(&ctx, None, &[("AB\n12", "Claire\nMartin")]).await?;

    let claire = "Claire Martin (code: AB 12)/";
    assert_eq!(recorded(&ctx).await?, [claire]);
    assert_eq!(rows_of(&ctx, "2026-01").await?, [(2, claire.to_string())]);
    Ok(())
}

/// PDU-S4 — a merged patient whose mistyped name is still in the workbook.
#[tokio::test]
async fn pdu_s4_the_mistake_is_still_in_the_workbook() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, &[("Alice Bernard", ""), ("Alise Bernard", "")]).await?;
    let duplicates = duplicates_of(&ctx);
    let recorded_twice = duplicates.list_pairs().await?;
    let pair = recorded_twice.first().expect("the pair to merge");
    let (alice, alise) = match pair.first.name.as_str() {
        "Alice Bernard" => (&pair.first, &pair.second),
        _ => (&pair.second, &pair.first),
    };
    duplicates.merge(&alice.id, &alise.id).await?;
    assert_eq!(recorded(&ctx).await?, ["Alice Bernard/"]);

    import_january(&ctx, None, &[("", "Alise Bernard")]).await?;

    assert_eq!(recorded(&ctx).await?, ["Alice Bernard/", "Alise Bernard/"]);
    assert_eq!(duplicates.list_pairs().await?.len(), 1);
    Ok(())
}

fn duplicates_of(ctx: &Ctx) -> PatientDuplicatesOrchestrator {
    let procedures = Arc::new(SqliteProcedureRepository::new(ctx.pool.clone()));
    PatientDuplicatesOrchestrator::new(
        ctx.patients.clone(),
        Arc::new(ProcedureService::new(procedures, Arc::new(EventBus::new()))),
        Arc::new(SqlxTransactionManager::new(ctx.pool.clone())),
    )
}
