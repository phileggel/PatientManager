//! What the log says of an anonymised copy (`docs/spec/core/statement-copy.md`, ASC-033).
//! Alone in its file, so in its process: another test reaching the same log call first,
//! with no subscriber, would turn it off.

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use patient_manager_app::{
    context::{fund::SqliteFundRepository, patient::SqlitePatientRepository},
    use_cases::fund_payment_reconciliation::statement_copy::StatementCopyService,
};
use sqlx::sqlite::SqlitePoolOptions;
use tracing_subscriber::fmt::MakeWriter;

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("the log").write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Log {
    type Writer = Self;
    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

#[tokio::test]
async fn asc_033_the_log_holds_three_numbers_and_nothing_else() -> anyhow::Result<()> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let service = StatementCopyService::new(
        Arc::new(SqlitePatientRepository::new(pool.clone())),
        Arc::new(SqliteFundRepository::new(pool)),
    );
    // One payment line, one line not recognised.
    let statement = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/fund_pdf/unparsed_line_present.pdf");
    let log = Log::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_ansi(false)
        .without_time()
        .finish();

    let capturing = tracing::subscriber::set_default(subscriber);
    service.prepare(&statement).await?;
    drop(capturing);

    let written = String::from_utf8(log.0.lock().expect("the log").clone())?;
    assert_eq!(
        written.trim(),
        "INFO backend: Statement copy prepared read=1 unread=1 refused_places=0"
    );
    Ok(())
}
