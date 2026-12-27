//! What the log says of a crash (`docs/spec/core/diagnostic-report.md`, DGR-032).
//! Alone in its file, so in its process: it replaces the panic hook.

use std::io::Write;
use std::sync::{Arc, Mutex};

use patient_manager_app::shared::logger::log_panic;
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

#[test]
fn dgr_032_a_crash_is_logged_with_its_place_and_not_its_message() {
    let log = Log::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_ansi(false)
        .without_time()
        .finish();
    std::panic::set_hook(Box::new(log_panic));

    let crash_line = line!() + 2;
    let crashed = tracing::subscriber::with_default(subscriber, || {
        std::panic::catch_unwind(|| panic!("a text of the document"))
    });
    drop(std::panic::take_hook());

    assert!(crashed.is_err());
    let written = String::from_utf8(log.0.lock().expect("the log").clone()).expect("text");
    let start = format!(
        "ERROR backend: Application panic place={}:{crash_line}:",
        file!()
    );
    assert!(written.starts_with(&start), "{written}");
    assert!(!written.contains("document"), "{written}");
}
