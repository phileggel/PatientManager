//! Reads a PDF in another process. On some files the library ends the process it runs in,
//! which nothing inside can catch: the application starts itself once more to read, and a
//! reading that stops is an unreadable PDF, not a closed application (#1270).

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use anyhow::Context;

use super::logger::BACKEND;
use super::pdf_extractor::{paged_text, read_pdf, PagedText};

const READ_A_PDF: &str = "--read-a-pdf";
/// The stack of the reading: a main thread's differs from one system to the other.
const STACK_BYTES: usize = 8 * 1024 * 1024;

const LONGEST_READING: Duration = Duration::from_secs(120);

static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// The first thing `main` does. Started to read a PDF, the program does only that: the PDF
/// comes on its input, its text goes on its output, and it ends here. Started as the
/// application, it keeps the program that will read.
pub fn read_if_asked() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == READ_A_PDF)
    {
        std::process::exit(answer_in_time());
    }
    if let Ok(program) = std::env::current_exe() {
        read_with(program);
    }
}

/// The program that reads the PDFs, the first one given. Without one, a unit test
/// reads a PDF in its own process, and a released application reads none.
pub fn read_with(program: PathBuf) {
    PROGRAM.get_or_init(|| program);
}

/// The code the program ends with, which the application's log gives: 0 the PDF is read, 1 it
/// is not a readable PDF, 2 the library panicked, 3 the reading took too long. The program
/// keeps the time itself: it ends though the application is closed.
fn answer_in_time() -> i32 {
    let (done, reading) = mpsc::channel();
    let read = move || done.send(answer().is_ok());
    let _started = thread::Builder::new().stack_size(STACK_BYTES).spawn(read);
    match reading.recv_timeout(LONGEST_READING) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(RecvTimeoutError::Disconnected) => 2,
        Err(RecvTimeoutError::Timeout) => 3,
    }
}

fn answer() -> anyhow::Result<()> {
    let mut bytes = Vec::new();
    io::stdin().read_to_end(&mut bytes)?;
    serde_json::to_writer(io::stdout(), &paged_text(&bytes)?)?;
    Ok(io::stdout().flush()?)
}

/// The text of a PDF file, read off the async runtime. The library panics on some files
/// too (#1165).
pub(crate) async fn read_apart(file_path: &Path) -> anyhow::Result<PagedText> {
    let path = file_path.to_path_buf();
    let reading = tokio::task::spawn_blocking(move || {
        let bytes = read_pdf(&path)?;
        match PROGRAM.get() {
            Some(program) => ask(program, &bytes),
            None if cfg!(debug_assertions) => Ok(paged_text(&bytes)?),
            None => anyhow::bail!("No program reads the PDFs"),
        }
    });
    reading.await.unwrap_or_else(|stopped| {
        Err(anyhow::Error::from(stopped).context("The PDF reading did not end"))
    })
}

/// The program takes the whole PDF before it answers: neither waits for the other. What it
/// says of a failure may quote the PDF, and is dropped.
fn ask(program: &Path, bytes: &[u8]) -> anyhow::Result<PagedText> {
    let mut reading = Command::new(program)
        .arg(READ_A_PDF)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("The PDF reading did not start")?;
    let given = (reading.stdin.take()).map_or(Ok(()), |mut input| input.write_all(bytes));
    let answer = reading
        .wait_with_output()
        .context("The PDF reading was lost")?;
    if !answer.status.success() {
        tracing::warn!(target: BACKEND, status = %answer.status, "The PDF reading stopped");
        anyhow::bail!("The PDF reading stopped");
    }
    given.context("The PDF was not given whole")?;
    serde_json::from_slice(&answer.stdout).context("The PDF reading gave no text")
}
