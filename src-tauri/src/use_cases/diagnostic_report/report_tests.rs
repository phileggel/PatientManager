use super::*;

/// The database's state as canned lines; `migrations` can be made to fail.
pub(crate) struct FakeDatabase {
    pub migrations_fail: bool,
}

impl FakeDatabase {
    pub(crate) fn healthy() -> Self {
        Self {
            migrations_fail: false,
        }
    }
}

#[async_trait::async_trait]
impl DatabaseDiagnostics for FakeDatabase {
    async fn migrations(&self) -> anyhow::Result<Vec<String>> {
        if self.migrations_fail {
            anyhow::bail!("no such table");
        }
        Ok(vec!["20260308 init ok".to_string()])
    }
    async fn integrity_check(&self) -> anyhow::Result<Vec<String>> {
        Ok(vec!["ok".to_string()])
    }
    async fn foreign_key_check(&self) -> anyhow::Result<Vec<String>> {
        Ok(vec!["0 violations".to_string()])
    }
    async fn row_counts(&self) -> anyhow::Result<Vec<String>> {
        Ok(vec!["fund: 1".to_string(), "patient: 1".to_string()])
    }
}

// Values a leak would carry: chosen so they cannot appear in the report by accident.
const PATIENT_NAME: &str = "Zzyxa Qwortuipe";
const PATIENT_SSN: &str = "2990199123456";
const FUND_NAME: &str = "Caisse Vraiment Unique";

#[tokio::test]
async fn test_dgr_021_the_report_carries_version_schema_checks_and_counts() {
    let database = FakeDatabase::healthy();
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    std::fs::write(
        &log,
        "2026-01-01T10:00:00Z  INFO backend: first line\n2026-01-01T10:00:01Z  WARN backend: last line\n",
    )
    .expect("write log");

    let report = build(&database, &log, "ABCD-EFGH").await;

    assert!(report.contains("Support code: ABCD-EFGH"));
    assert!(report.contains(&format!("App version: {}", env!("CARGO_PKG_VERSION"))));
    assert!(report.contains("== Migrations ==\n20260308 init ok\n"));
    assert!(report.contains("== Integrity check ==\nok\n"));
    assert!(report.contains("== Foreign key check ==\n0 violations\n"));
    assert!(report.contains("patient: 1\n"));
    assert!(report.contains("fund: 1\n"));
    assert!(report.contains(
        "== Last log lines ==\n2026-01-01T10:00:00Z  INFO backend: first line\n2026-01-01T10:00:01Z  WARN backend: last line\n"
    ));
}

/// DGR-S3 — the failure of Monday is out of the last 2,000 messages of the week.
#[tokio::test]
async fn test_dgr_021_only_the_last_two_thousand_log_lines_are_kept() {
    let database = FakeDatabase::healthy();
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    let lines: Vec<String> = (0..3000)
        .map(|i| {
            let target = if i % 2 == 0 { "backend" } else { "frontend" };
            format!("2026-01-01T10:00:00Z  INFO {target}: line {i}")
        })
        .collect();
    std::fs::write(&log, lines.join("\n")).expect("write log");

    let report = build(&database, &log, "ABCD-EFGH").await;

    assert!(!report.contains(": line 999\n"), "older lines are left out");
    assert!(report.contains(": line 1000\n"));
    assert!(report.contains(": line 2999\n"));
}

/// DGR-S1 — the failed save told by the screen as well as by the backend.
#[tokio::test]
async fn test_dgr_022_the_screens_lines_are_kept_and_a_librarys_is_not() {
    let database = FakeDatabase::healthy();
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    std::fs::write(
        &log,
        format!(
            "2026-01-01T10:00:00Z ERROR backend: save failed\n\
             2026-01-01T10:00:01Z ERROR frontend: the save was refused\n\
             2026-01-01T10:00:02Z DEBUG some_crate::module: {PATIENT_SSN}\n\
             2026-01-01T10:00:03Z DEBUG frontend_crate: {PATIENT_NAME}\n\
             a continuation line naming {FUND_NAME}\n"
        ),
    )
    .expect("write log");

    let report = build(&database, &log, "ABCD-EFGH").await;

    assert!(report.contains("backend: save failed\n"));
    assert!(report.contains("frontend: the save was refused\n"));
    for leaked in [PATIENT_NAME, PATIENT_SSN, FUND_NAME] {
        assert!(
            !report.contains(leaked),
            "the report must not contain {leaked}"
        );
    }
}

#[tokio::test]
async fn test_dgr_025_a_section_that_fails_is_reported_and_the_rest_is_kept() {
    let database = FakeDatabase {
        migrations_fail: true,
    };
    let dir = tempfile::tempdir().expect("tempdir");

    let report = build(&database, &dir.path().join("app.log"), "ABCD-EFGH").await;

    assert!(report.contains("== Migrations ==\nunavailable: "));
    assert!(report.contains("patient: 1\n"));
    assert!(report.contains("== Last log lines ==\n(no log file)\n"));
}

#[tokio::test]
async fn test_dgr_025_an_unreadable_log_is_reported_as_unavailable() {
    let database = FakeDatabase::healthy();
    let dir = tempfile::tempdir().expect("tempdir");
    // A folder where the log file should be: it exists and cannot be read as a file.
    let log = dir.path().join("app.log");
    std::fs::create_dir(&log).expect("create folder");

    let report = build(&database, &log, "ABCD-EFGH").await;

    assert!(report.contains("== Last log lines ==\nunavailable: the log file cannot be read"));
    assert!(
        report.contains("patient: 1\n"),
        "the other parts are still produced"
    );
}

#[test]
fn test_dgr_020_every_character_is_drawn_from_the_whole_alphabet() {
    // The seventh character used to come from a UUID byte with fixed bits,
    // which left it sixteen possible values: over many codes, it takes more.
    let seventh: std::collections::BTreeSet<char> = (0..400)
        .filter_map(|_| new_support_code().chars().nth(7))
        .collect();
    assert!(
        seventh.len() > 16,
        "got only {} distinct characters",
        seventh.len()
    );
}

#[test]
fn test_dgr_020_a_support_code_is_two_groups_of_four_unambiguous_characters() {
    let code = new_support_code();
    let (left, right) = code.split_once('-').expect("one dash");
    assert_eq!((left.len(), right.len()), (4, 4));
    assert!(code
        .bytes()
        .all(|b| b == b'-' || CODE_ALPHABET.contains(&b)));
    assert_ne!(
        code,
        new_support_code(),
        "codes differ from one report to the next"
    );
}

#[test]
fn test_dgr_030_a_log_of_unknown_origin_is_emptied() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    std::fs::write(&log, "written by an older version\n").expect("write log");

    reset_log_on_version_change(dir.path(), "1.2.3").expect("reset");

    let marker = std::fs::read_to_string(dir.path().join(LOG_VERSION_MARKER)).expect("marker");
    assert!(!log.exists(), "the older version's log is removed");
    assert_eq!(marker, "1.2.3");
}

#[test]
fn test_dgr_030_a_log_marked_by_another_version_is_emptied() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    reset_log_on_version_change(dir.path(), "1.2.2").expect("older start");
    std::fs::write(&log, "written by 1.2.2\n").expect("write log");

    reset_log_on_version_change(dir.path(), "1.2.3").expect("newer start");

    assert!(!log.exists(), "the other version's log is removed");
}

#[test]
fn test_dgr_031_a_reset_that_cannot_be_done_is_reported_not_fatal() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("no-such-folder");

    let result = reset_log_on_version_change(&missing, "1.2.3");

    assert!(
        result.is_err(),
        "the caller gets the failure and decides to carry on"
    );
}

#[test]
fn test_dgr_030_the_log_of_the_same_version_is_kept() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    reset_log_on_version_change(dir.path(), "1.2.3").expect("first start");
    std::fs::write(&log, "written by this version\n").expect("write log");

    reset_log_on_version_change(dir.path(), "1.2.3").expect("second start");

    let kept = std::fs::read_to_string(&log).expect("log");
    assert_eq!(kept, "written by this version\n");
}

fn failure() -> StartupFailure {
    use super::super::startup_failure::StartupStage;
    StartupFailure {
        stage: StartupStage::Migration,
        migration_version: Some(20261114),
        migration_description: Some("fund group one bank entry".to_string()),
        cause: "UNIQUE constraint failed: link.group_id".to_string(),
        backup_taken: true,
    }
}

#[test]
fn test_dgr_043_the_failure_report_holds_the_failure_and_this_start_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    std::fs::write(
        &log,
        format!(
            "2026-01-01T09:00:00Z  INFO backend: {START_LINE}\n\
             2026-01-01T09:00:01Z  INFO backend: an earlier start\n\
             2026-01-01T10:00:00Z  INFO backend: {START_LINE} version=\"0.31.0\"\n\
             2026-01-01T10:00:01Z  INFO frontend: [Main] {PATIENT_NAME}\n\
             2026-01-01T10:00:02Z ERROR backend: A database migration failed\n"
        ),
    )
    .expect("write log");

    let report = build_startup_failure(&failure(), Some(&log), "ABCD-EFGH");

    assert!(report.contains("Support code: ABCD-EFGH"));
    assert!(report.contains(&format!("App version: {}", env!("CARGO_PKG_VERSION"))));
    assert!(report.contains("Stage: migration"));
    assert!(report.contains("Migration: 20261114 fund group one bank entry"));
    assert!(report.contains("Cause: UNIQUE constraint failed: link.group_id"));
    assert!(report.contains("Backup taken before the failure: yes"));
    assert!(report.contains("A database migration failed"));
    assert!(
        !report.contains("an earlier start"),
        "an earlier start is left out"
    );
    assert!(!report.contains(PATIENT_NAME), "a screen line is left out");
    assert!(
        !report.contains("== Migrations =="),
        "nothing read from the database"
    );
    assert!(!report.contains("== Row counts =="));
}

#[test]
fn test_dgr_043a_a_long_start_up_keeps_its_last_lines_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    let mut text = format!("2026-01-01T10:00:00Z  INFO backend: {START_LINE}\n");
    for i in 0..START_LOG_LINES + 10 {
        text.push_str(&format!("2026-01-01T10:00:01Z  INFO backend: step {i}\n"));
    }
    std::fs::write(&log, text).expect("write log");

    let report = build_startup_failure(&failure(), Some(&log), "ABCD-EFGH");

    assert!(
        !report.contains(START_LINE),
        "the oldest lines are left out"
    );
    assert!(!report.contains("step 9\n"));
    assert!(report.contains(&format!("step {}", START_LOG_LINES + 9)));
}

#[test]
fn test_dgr_043a_with_no_start_up_line_every_kept_line_is_there() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    std::fs::write(
        &log,
        "2026-01-01T10:00:00Z  INFO backend: first\n2026-01-01T10:00:01Z  INFO backend: second\n",
    )
    .expect("write log");

    let report = build_startup_failure(&failure(), Some(&log), "ABCD-EFGH");

    assert!(report.contains("backend: first"));
    assert!(report.contains("backend: second"));
}

#[test]
fn test_dgr_043a_a_missing_log_file_reads_no_log_file() {
    let dir = tempfile::tempdir().expect("tempdir");

    let report = build_startup_failure(&failure(), Some(&dir.path().join("app.log")), "ABCD-EFGH");

    assert!(report.contains("(no log file)"));
}

#[test]
fn test_dgr_043_without_a_log_the_report_says_so() {
    let report = build_startup_failure(&failure(), None, "ABCD-EFGH");

    assert!(report.contains("Stage: migration"));
    assert!(report.contains("(no log file)"));
}

/// A backend line naming a file under the user's home folder (DGR-032A).
fn home_line() -> (String, String) {
    let home = secure_path::user_home().expect("a home folder");
    let backup = home.join(".local/share/app/patient_manager.db.bak");
    let line = format!(
        "2026-01-01T10:00:01Z  INFO backend: Database backup complete backup_path={}",
        backup.display()
    );
    (line, home.display().to_string())
}

#[tokio::test]
async fn test_dgr_032a_the_diagnostic_report_writes_the_home_folder_as_a_tilde() {
    let database = FakeDatabase::healthy();
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    let (line, home) = home_line();
    std::fs::write(&log, &line).expect("write log");

    let report = build(&database, &log, "ABCD-EFGH").await;

    assert!(report.contains("backup_path=~/.local/share/app/patient_manager.db.bak"));
    assert!(!report.contains(&home), "no home folder in the report");
    let on_disk = std::fs::read_to_string(&log).expect("read log");
    assert_eq!(on_disk, line, "the log file keeps its line");
}

#[test]
fn test_dgr_032a_the_failure_report_writes_the_home_folder_as_a_tilde() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("app.log");
    let (line, home) = home_line();
    std::fs::write(
        &log,
        format!("2026-01-01T10:00:00Z  INFO backend: {START_LINE}\n{line}\n"),
    )
    .expect("write log");

    let report = build_startup_failure(&failure(), Some(&log), "ABCD-EFGH");

    assert!(report.contains("backup_path=~/.local/share/app/patient_manager.db.bak"));
    assert!(!report.contains(&home), "no home folder in the report");
}
