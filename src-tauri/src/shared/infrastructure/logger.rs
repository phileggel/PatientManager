#[cfg(feature = "app")]
#[tauri::command]
pub fn log_frontend(level: String, message: String) {
    let message = frontend_line(&message);
    match level.as_str() {
        "trace" => tracing::trace!(target: FRONTEND, "{}", message),
        "debug" => tracing::debug!(target: FRONTEND, "{}", message),
        "info" => tracing::info!(target: FRONTEND,  "{}", message),
        "warn" => tracing::warn!(target: FRONTEND,  "{}", message),
        "error" => tracing::error!(target: FRONTEND, "{}", message),
        _ => tracing::info!(target: FRONTEND,  "{}", message),
    }
}

pub const FRONTEND: &str = "frontend";
pub const BACKEND: &str = "backend";

/// Where in the code a crash happened. The library that reads a PDF builds some of its
/// messages from the document: a crash is named by its place, never by its message (DGR-032).
pub fn panic_place(info: &std::panic::PanicHookInfo<'_>) -> String {
    (info.location()).map_or_else(|| "unknown".to_string(), ToString::to_string)
}

/// The panic hook's log line.
pub fn log_panic(info: &std::panic::PanicHookInfo<'_>) {
    tracing::error!(target: BACKEND, place = %panic_place(info), "Application panic");
}

/// Why a task run apart did not end, for a log: a fixed word, since the text of the error
/// repeats the message of the crash (DGR-032).
pub(crate) fn why_it_stopped(joined: &tokio::task::JoinError) -> &'static str {
    if joined.is_panic() {
        "panicked"
    } else {
        "cancelled"
    }
}

/// The longest message written from the WebView, in bytes (#465).
#[cfg(any(feature = "app", test))]
const FRONTEND_LINE_MAX: usize = 2048;

/// A message from the WebView as the log writes it. One line per message: a
/// line break could otherwise start a line that reads as written by the backend
/// (DGR-022). Capped: the WebView is outside the trust boundary, and a message
/// of any size would otherwise reach the log file whole (#465).
#[cfg(any(feature = "app", test))]
fn frontend_line(message: &str) -> String {
    let line = message.replace(['\n', '\r'], " ");
    if line.len() <= FRONTEND_LINE_MAX {
        return line;
    }
    let mut end = FRONTEND_LINE_MAX;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} [truncated]", &line[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dgr_032_a_task_that_crashed_is_named_by_a_fixed_word() {
        let crashed = tokio::task::spawn_blocking(|| panic!("a text of the document"));
        let crashed = crashed.await.expect_err("crashed");
        assert_eq!(why_it_stopped(&crashed), "panicked");

        let stopped = tokio::spawn(std::future::pending::<()>());
        stopped.abort();
        let stopped = stopped.await.expect_err("stopped");
        assert_eq!(why_it_stopped(&stopped), "cancelled");
    }

    #[test]
    fn test_frontend_line_with_line_breaks_is_one_line() {
        assert_eq!(frontend_line("a\nb\rc"), "a b c");
    }

    #[test]
    fn test_frontend_line_at_the_cap_is_kept_whole() {
        let message = "x".repeat(FRONTEND_LINE_MAX);
        assert_eq!(frontend_line(&message), message);
    }

    #[test]
    fn test_frontend_line_past_the_cap_is_truncated() {
        let line = frontend_line(&"x".repeat(FRONTEND_LINE_MAX * 10));
        assert_eq!(
            line,
            format!("{} [truncated]", "x".repeat(FRONTEND_LINE_MAX))
        );
    }

    #[test]
    fn test_frontend_line_past_the_cap_cuts_on_a_character_boundary() {
        // "é" is two bytes: the cap falls inside the last one
        let line = frontend_line(&format!("x{}", "é".repeat(FRONTEND_LINE_MAX)));
        assert!(line.ends_with(" [truncated]"));
        assert!(line.len() <= FRONTEND_LINE_MAX + " [truncated]".len());
    }
}
