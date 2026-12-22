//! The content of the diagnostic report (DGR-020 to DGR-025, DGR-030) and of the
//! start-up failure report (DGR-043, DGR-043A): the database's technical state
//! comes from `DatabaseDiagnostics`, the log lines from the log file (DGR-032A).

use std::fmt::Write as _;
use std::path::Path;

use crate::shared::db_diagnostics::DatabaseDiagnostics;
use crate::shared::secure_path;

use super::startup_failure::{without_home, StartupFailure, StartupStage};

/// How many trailing log lines the report carries (DGR-021).
const LOG_LINES: usize = 2_000;
/// How many the start-up failure report carries (DGR-043A).
const START_LOG_LINES: usize = 200;
/// Unambiguous characters for a support code read aloud or retyped: no 0/O, 1/I.
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/// How the lines of the backend and of the screens name their target in the log
/// file (`shared::logger::BACKEND`, `FRONTEND`).
const BACKEND_LOG_PREFIX: &str = "backend:";
const FRONTEND_LOG_PREFIX: &str = "frontend:";
/// Beside the log file: the version that wrote it (DGR-030).
const LOG_VERSION_MARKER: &str = "app.log.version";
/// The message of the line that opens a start (`app::initialize_app`, DGR-043).
pub const START_LINE: &str = "Initializing application backend";

/// DGR-020 — an eight-character code, `XXXX-XXXX`.
pub(super) fn new_support_code() -> String {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    // Bytes 6 and 8 of a v4 UUID carry fixed version and variant bits: the
    // code only uses bytes that are random in full.
    let random = bytes
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 6 && *i != 8)
        .map(|(_, byte)| *byte);
    let mut code = String::with_capacity(9);
    for (i, byte) in random.take(8).enumerate() {
        if i == 4 {
            code.push('-');
        }
        let pick = CODE_ALPHABET
            .iter()
            .cycle()
            .nth(usize::from(byte))
            .copied()
            .unwrap_or(b'A');
        code.push(char::from(pick));
    }
    code
}

/// DGR-030 — empty the log when another version wrote it, so the report's log
/// lines only ever come from code that never logs patient data (B44). Runs
/// before logging starts, so it reports failures to the caller instead.
pub fn reset_log_on_version_change(log_dir: &Path, version: &str) -> std::io::Result<()> {
    let marker = log_dir.join(LOG_VERSION_MARKER);
    let written_by = std::fs::read_to_string(&marker).unwrap_or_default();
    if written_by.trim() == version {
        return Ok(());
    }
    let log_file = log_dir.join("app.log");
    if log_file.exists() {
        std::fs::remove_file(&log_file)?;
    }
    std::fs::write(&marker, version)
}

/// DGR-021 — the whole report. DGR-025: a section that cannot be collected says
/// so and the report is still produced.
pub(super) async fn build(
    database: &dyn DatabaseDiagnostics,
    log_file: &Path,
    support_code: &str,
) -> String {
    let mut out = String::new();
    header(&mut out, "PatientManager diagnostic report", support_code);

    section(&mut out, "Migrations", database.migrations().await);
    section(
        &mut out,
        "Integrity check",
        database.integrity_check().await,
    );
    section(
        &mut out,
        "Foreign key check",
        database.foreign_key_check().await,
    );
    section(&mut out, "Row counts", database.row_counts().await);
    section(&mut out, "Last log lines", last_log_lines(log_file));
    out
}

/// DGR-043 — the report of a start that failed: no part read from the database.
pub(super) fn build_startup_failure(
    failure: &StartupFailure,
    log_file: Option<&Path>,
    support_code: &str,
) -> String {
    let mut out = String::new();
    header(
        &mut out,
        "PatientManager start-up failure report",
        support_code,
    );

    let _ = writeln!(out, "\n== Start-up failure ==");
    let _ = writeln!(out, "Stage: {}", stage_name(failure.stage));
    if let Some(version) = failure.migration_version {
        let description = failure.migration_description.as_deref().unwrap_or("");
        let _ = writeln!(out, "Migration: {version} {description}");
    }
    let _ = writeln!(out, "Cause: {}", failure.cause);
    let backup = if failure.backup_taken { "yes" } else { "no" };
    let _ = writeln!(out, "Backup taken before the failure: {backup}");

    let lines = match log_file {
        Some(log_file) => start_log_lines(log_file),
        None => Ok(vec!["(no log file)".to_string()]),
    };
    section(&mut out, "Log lines of this start-up", lines);
    out
}

/// The stage as the wire names it (DGR-040, DGR-045), so the report and the screen agree.
fn stage_name(stage: StartupStage) -> String {
    serde_json::to_value(stage)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{stage:?}"))
}

/// DGR-043A — the backend's lines from the last one that opens a start-up, at
/// most the last `START_LOG_LINES` of them.
fn start_log_lines(log_file: &Path) -> anyhow::Result<Vec<String>> {
    let lines = log_lines(log_file, &[BACKEND_LOG_PREFIX])?;
    let start = lines
        .iter()
        .rposition(|line| line.contains(START_LINE))
        .unwrap_or(0)
        .max(lines.len().saturating_sub(START_LOG_LINES));
    Ok(lines.into_iter().skip(start).collect())
}

/// DGR-021 — the support code, the time, the version and the system.
fn header(out: &mut String, title: &str, support_code: &str) {
    let _ = writeln!(out, "{title}");
    let _ = writeln!(out, "Support code: {support_code}");
    let _ = writeln!(
        out,
        "Generated (UTC): {}",
        chrono::Utc::now().format("%Y-%m-%d %H:%M:%S")
    );
    let _ = writeln!(out, "App version: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        out,
        "System: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
}

fn section(out: &mut String, title: &str, lines: anyhow::Result<Vec<String>>) {
    let _ = writeln!(out, "\n== {title} ==");
    match lines {
        Ok(lines) if lines.is_empty() => {
            let _ = writeln!(out, "(none)");
        }
        Ok(lines) => {
            for line in lines {
                let _ = writeln!(out, "{line}");
            }
        }
        // The error text names a SQLite or I/O failure, never a row's content.
        Err(e) => {
            let _ = writeln!(out, "unavailable: {e}");
        }
    }
}

/// DGR-022 — whether one of `targets` wrote the line. A dependency's line can carry
/// a file name or a message, so it never reaches a report; the backend's lines (B44)
/// and the screens' (DGR-033) carry no patient data. The line format is tracing's:
/// `<time> <LEVEL> <target>: <message>`.
fn is_written_by(line: &str, targets: &[&str]) -> bool {
    line.split_whitespace()
        .nth(2)
        .is_some_and(|target| targets.contains(&target))
}

fn last_log_lines(log_file: &Path) -> anyhow::Result<Vec<String>> {
    let lines = log_lines(log_file, &[BACKEND_LOG_PREFIX, FRONTEND_LOG_PREFIX])?;
    let skipped = lines.len().saturating_sub(LOG_LINES);
    Ok(lines.into_iter().skip(skipped).collect())
}

/// The lines `targets` wrote (DGR-022), the user's home folder written `~`
/// (DGR-032A), or `(no log file)` (DGR-021).
fn log_lines(log_file: &Path, targets: &[&str]) -> anyhow::Result<Vec<String>> {
    let bytes = match std::fs::read(log_file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(vec!["(no log file)".to_string()]);
        }
        // The kind only: an I/O error's text can carry the path.
        Err(e) => anyhow::bail!("the log file cannot be read ({})", e.kind()),
    };
    let text = String::from_utf8_lossy(&bytes);
    let home = secure_path::user_home();
    Ok(text
        .lines()
        .filter(|line| is_written_by(line, targets))
        .map(|line| without_home(line.to_string(), home.as_deref()))
        .collect())
}

#[cfg(test)]
#[path = "report_tests.rs"]
pub(crate) mod tests;
