//! Path validation for Tauri commands that accept user-controlled paths.
//!
//! The renderer can fabricate IPC payloads, so paths arriving from
//! `commands.*` must canonicalize and resolve under an allowed root before
//! the backend touches the filesystem. The native file picker is the user's
//! authorization gesture, but the path string travels back through the
//! WebView and could be tampered with — this module catches that case.
//!
//! The current policy is permissive: the user's home directory is the sole
//! allowed root, but for a path the backend's own dialog gave, which can be
//! anywhere the computer reaches (ADR-012).
//!
//! Callers pass an `allowed_root` explicitly (see [`user_home`] for the
//! standard resolution) so the validator stays pure and trivially testable.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The app's own directories (its data, its logs), set once at startup: no
/// renderer-supplied path may resolve inside them (#512).
static APP_DIRS: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// Outcome of a failed [`validate_user_path`] call.
#[derive(Debug)]
pub enum PathValidationError {
    /// `std::fs::canonicalize` failed (path missing, broken symlink,
    /// permission denied during traversal, parent directory missing for a
    /// new-file write, etc.).
    Canonicalize(std::io::Error),
    /// `std::fs::metadata` failed on the canonical path. In practice this
    /// is a TOCTOU race (deletion between canonicalize and stat) or a
    /// permission change — the path canonicalized successfully but cannot
    /// be inspected to verify it is a regular file.
    Stat(std::io::Error),
    /// Canonical path falls outside the configured allowed root.
    OutsideAllowedRoot,
    /// Canonical path falls inside one of the app's own directories, which
    /// hold the database and the logs.
    InsideAppData,
    /// Path resolves to something other than a regular file (directory,
    /// symlink to a directory, device, etc.).
    NotRegularFile,
    /// Path's extension does not match the policy's expected list.
    ExtensionMismatch {
        expected: &'static [&'static str],
        found: Option<String>,
    },
    /// Raw path is malformed (no parent directory, empty file name, etc.).
    InvalidPath,
    /// A symbolic link already sits at the name of a file to create: writing
    /// there would follow it, possibly out of the allowed root.
    SymlinkAtDestination,
}

impl fmt::Display for PathValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Canonicalize(e) => write!(f, "Cannot canonicalize path: {e}"),
            Self::Stat(e) => write!(f, "Cannot stat path: {e}"),
            Self::OutsideAllowedRoot => {
                write!(f, "Path is outside the allowed root directory")
            }
            Self::InsideAppData => write!(f, "Path is inside the app data directory"),
            Self::NotRegularFile => write!(f, "Path is not a regular file"),
            Self::ExtensionMismatch { expected, found } => match found {
                Some(ext) => write!(
                    f,
                    "Unexpected file extension: got '{ext}', expected one of {expected:?}"
                ),
                None => write!(f, "File has no extension, expected one of {expected:?}"),
            },
            Self::InvalidPath => write!(f, "Path is malformed"),
            Self::SymlinkAtDestination => write!(f, "Destination is a symbolic link"),
        }
    }
}

impl std::error::Error for PathValidationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Canonicalize(e) | Self::Stat(e) => Some(e),
            _ => None,
        }
    }
}

/// What kind of file-existence check the policy should apply.
pub enum PathPolicy {
    /// Path must exist and resolve to a regular file under the allowed root.
    /// Used for read-side commands.
    ExistingFile { extensions: &'static [&'static str] },
    /// Parent must exist and resolve under the allowed root; the file leaf
    /// itself may not yet exist, or be a regular file the save dialog asked to
    /// replace — never a symbolic link. Used for write-side commands.
    NewFileInExistingDir { extensions: &'static [&'static str] },
}

/// Resolve the user's home directory from the platform-standard env var.
/// Unix: `$HOME`. Windows: `%USERPROFILE%`. Returns `None` if unset.
pub fn user_home() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// Records the app's own directories, once at startup, so that
/// [`validate_user_path`] refuses any path inside them. A directory that
/// cannot be canonicalised is recorded as given, so the refusal never turns
/// off: the app creates the directories just before this call.
pub fn refuse_app_dirs(dirs: &[&Path]) {
    let recorded = dirs
        .iter()
        .map(|dir| {
            fs::canonicalize(dir).unwrap_or_else(|e| {
                tracing::error!(target: crate::BACKEND, error = %e, "App directory not canonicalised: refused as given");
                dir.to_path_buf()
            })
        })
        .collect();
    if APP_DIRS.set(recorded).is_err() {
        tracing::error!(target: crate::BACKEND, "App directories already recorded");
    }
}

/// Validate a renderer-supplied path against `allowed_root`, refusing the
/// app directories recorded by [`refuse_app_dirs`].
///
/// On success returns the canonical path — callers MUST use the returned
/// `PathBuf` for any subsequent filesystem operation, never the original
/// raw input. Otherwise canonicalization gains achieved here are lost.
pub fn validate_user_path(
    raw: &str,
    allowed_root: &Path,
    policy: PathPolicy,
) -> Result<PathBuf, PathValidationError> {
    validate(Path::new(raw), Some(allowed_root), app_dirs(), policy)
}

/// [`validate_user_path`] for a path the backend's own dialog gave: no root, everything else
/// alike (ADR-012, DBB-015). Never for one that went through the WebView.
pub fn validate_picked_path(
    picked: &Path,
    policy: PathPolicy,
) -> Result<PathBuf, PathValidationError> {
    validate(picked, None, app_dirs(), policy)
}

/// Refuses a folder the backend's own dialog gave when it is the app's (DBB-015). One that
/// cannot be reached is not refused: writing there says why.
pub fn refuse_app_folder(picked: &Path) -> Result<(), PathValidationError> {
    refuse_inside(picked, app_dirs())
}

fn refuse_inside(picked: &Path, refused_dirs: &[PathBuf]) -> Result<(), PathValidationError> {
    match fs::canonicalize(picked) {
        Ok(folder) if refused_dirs.iter().any(|dir| folder.starts_with(dir)) => {
            Err(PathValidationError::InsideAppData)
        }
        _ => Ok(()),
    }
}

fn app_dirs() -> &'static [PathBuf] {
    APP_DIRS.get().map(Vec::as_slice).unwrap_or_default()
}

/// [`validate_user_path`] with the refused directories given, already canonical.
fn validate(
    raw_path: &Path,
    allowed_root: Option<&Path>,
    refused_dirs: &[PathBuf],
    policy: PathPolicy,
) -> Result<PathBuf, PathValidationError> {
    let canonical_root = allowed_root
        .map(std::fs::canonicalize)
        .transpose()
        .map_err(PathValidationError::Canonicalize)?;

    let (canonical, extensions) = match policy {
        PathPolicy::ExistingFile { extensions } => {
            let canonical =
                std::fs::canonicalize(raw_path).map_err(PathValidationError::Canonicalize)?;
            let metadata = std::fs::metadata(&canonical).map_err(PathValidationError::Stat)?;
            if !metadata.is_file() {
                return Err(PathValidationError::NotRegularFile);
            }
            (canonical, extensions)
        }
        PathPolicy::NewFileInExistingDir { extensions } => {
            let parent = raw_path.parent().ok_or(PathValidationError::InvalidPath)?;
            let leaf = raw_path
                .file_name()
                .ok_or(PathValidationError::InvalidPath)?;
            let canonical_parent =
                std::fs::canonicalize(parent).map_err(PathValidationError::Canonicalize)?;
            let destination = canonical_parent.join(leaf);
            // Only the folder was canonicalised: a link at the leaf would be followed on write.
            // A leaf that cannot be inspected is not refused here: the write fails on the same error.
            if std::fs::symlink_metadata(&destination).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(PathValidationError::SymlinkAtDestination);
            }
            (destination, extensions)
        }
    };

    if canonical_root.is_some_and(|root| !canonical.starts_with(root)) {
        return Err(PathValidationError::OutsideAllowedRoot);
    }
    if refused_dirs.iter().any(|dir| canonical.starts_with(dir)) {
        return Err(PathValidationError::InsideAppData);
    }

    let ext = canonical
        .extension()
        .and_then(|os| os.to_str())
        .map(|s| s.to_ascii_lowercase());
    // `ext` is already lowercased above; the allow-list entries are
    // expected lowercase too (callers pass `&["pdf"]`, not `&["PDF"]`),
    // so a plain `==` is sufficient.
    let matches = ext.as_deref().is_some_and(|e| extensions.contains(&e));
    if !matches {
        return Err(PathValidationError::ExtensionMismatch {
            expected: extensions,
            found: ext,
        });
    }

    Ok(canonical)
}

/// Writes `dest` through a new file beside it (`create_new`), renamed over
/// `dest` once written: an existing file is replaced, and a link planted at
/// that name after validation is replaced too, its target never written (#512).
/// The new file is readable by its owner only (unix), and removed when
/// anything fails.
pub fn write_replacing(
    dest: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    write_through(&temp_beside(dest)?, dest, write)
}

/// A new name beside `dest` for [`write_through`]: short, whatever the leaf's length.
pub(crate) fn temp_beside(dest: &Path) -> io::Result<PathBuf> {
    if dest.file_name().is_none() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    Ok(dest.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4().simple())))
}

/// Whether `path` has a name [`temp_beside`] gives.
pub(crate) fn is_temp_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix('.')?.strip_suffix(".tmp"))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// [`write_replacing`] through a name the caller knows beforehand.
pub(crate) fn write_through(
    temp: &Path,
    dest: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(temp)
        .and_then(|mut file| {
            write(&mut file)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(temp, dest));
    if written.is_err() {
        let _ = fs::remove_file(temp);
    }
    written
}

#[cfg(test)]
#[path = "secure_path_tests.rs"]
mod tests;
