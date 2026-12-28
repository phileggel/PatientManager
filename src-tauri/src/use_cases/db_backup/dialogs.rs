//! The native dialogs the backend opens for a backup: the path never goes through the WebView
//! (ADR-012).

use std::path::PathBuf;

use serde::Deserialize;
use specta::Type;
use tauri::WebviewWindow;
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use tokio::sync::oneshot;

/// What the screen writes on a dialog, in the user's language.
#[derive(Debug, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct BackupDialogTexts {
    pub title: String,
    /// What the kind of file is called.
    pub file_kind: String,
}

type Answer = Box<dyn FnOnce(Option<FilePath>) + Send>;

fn dialog(
    window: &WebviewWindow,
    title: &str,
    start: Option<PathBuf>,
) -> FileDialogBuilder<tauri::Wry> {
    let dialog = window.dialog().file().set_parent(window).set_title(title);
    match start {
        Some(folder) => dialog.set_directory(folder),
        None => dialog,
    }
}

/// What the user picks, none when they give up.
async fn answered(open: impl FnOnce(Answer)) -> Option<PathBuf> {
    let (answer, picked) = oneshot::channel();
    open(Box::new(move |path| drop(answer.send(path))));
    picked.await.ok().flatten()?.into_path().ok()
}

pub(super) async fn pick_folder(
    window: &WebviewWindow,
    title: &str,
    start: Option<PathBuf>,
) -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(folder) = e2e_folder() {
        return Some(folder);
    }
    answered(|answer| dialog(window, title, start).pick_folder(answer)).await
}

pub(super) async fn pick_destination(
    window: &WebviewWindow,
    texts: &BackupDialogTexts,
    start: Option<PathBuf>,
    name: &str,
) -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(folder) = e2e_folder() {
        return Some(folder.join(name));
    }
    answered(|answer| {
        dialog(window, &texts.title, start)
            .add_filter(&texts.file_kind, &["gz"])
            .set_file_name(name)
            .save_file(answer);
    })
    .await
}

pub(super) async fn pick_backup(
    window: &WebviewWindow,
    texts: &BackupDialogTexts,
    start: Option<PathBuf>,
) -> Option<PathBuf> {
    answered(|answer| {
        dialog(window, &texts.title, start)
            .add_filter(&texts.file_kind, &["gz"])
            .pick_file(answer);
    })
    .await
}

/// The folder an E2E test answers with: it cannot drive a native dialog (ADR-012). Compiled
/// out of the released application.
#[cfg(debug_assertions)]
fn e2e_folder() -> Option<PathBuf> {
    std::env::var_os("PATIENT_MANAGER_E2E_BACKUP_FOLDER").map(PathBuf::from)
}
