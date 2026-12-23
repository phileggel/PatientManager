use super::*;
use crate::shared::infrastructure::db::Database;
use tempfile::{tempdir, TempDir};

/// A database folder, and the folder chosen for a backup, inside a root.
struct Folders {
    _root: TempDir,
    data: PathBuf,
    chosen: PathBuf,
}

fn folders() -> Folders {
    let root = tempdir().expect("tempdir");
    let (data, chosen) = (root.path().join("data"), root.path().join("chosen"));
    fs::create_dir(&data).expect("data folder");
    fs::create_dir(&chosen).expect("chosen folder");
    Folders {
        _root: root,
        data,
        chosen,
    }
}

impl Folders {
    /// An export the application did not survive: its note, and what it had written.
    fn interrupted_export(&self) -> PathBuf {
        let temp = secure_path::temp_beside(&self.chosen.join("backup.gz")).expect("a name");
        ExportNote::write(&self.data, &temp).expect("the note");
        fs::write(&temp, b"half a copy").expect("the leftover");
        temp
    }

    fn notes(&self) -> usize {
        (fs::read_dir(&self.data).expect("readable").flatten())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(NOTE_SUFFIX))
            .count()
    }

    async fn start(&self) {
        Database::new(self.data.clone(), false)
            .await
            .expect("the application opens");
    }
}

#[test]
fn dbb_012_a_start_removes_every_leftover_and_nothing_else_in_the_folder() {
    let folders = folders();
    let last_week = folders.chosen.join("last-week.gz");
    let someone_else_s = folders.chosen.join(".0123456789abcdef0123456789abcdef.tmp");
    fs::write(&last_week, b"a backup").expect("write");
    fs::write(&someone_else_s, b"not noted").expect("write");
    let leftovers = [folders.interrupted_export(), folders.interrupted_export()];

    remove_leftovers(&folders.data);

    assert!(leftovers.iter().all(|temp| !temp.exists()));
    assert!(last_week.exists());
    assert!(someone_else_s.exists());
    assert_eq!(folders.notes(), 0);
}

#[tokio::test]
async fn dbb_s4_the_power_goes_out_during_a_backup() {
    let folders = folders();
    let last_week = folders.chosen.join("last-week.gz");
    fs::write(&last_week, b"a backup").expect("write");
    let copy = folders.interrupted_export();

    folders.start().await;

    assert!(!copy.exists());
    assert!(last_week.exists());
}

#[tokio::test]
async fn dbb_s5_the_folder_was_renamed_before_the_next_start() {
    let folders = folders();
    let copy = folders.interrupted_export();
    let renamed = folders.chosen.with_file_name("renamed");
    fs::rename(&folders.chosen, &renamed).expect("rename");
    let copy_away = renamed.join(copy.file_name().expect("a name"));

    folders.start().await;
    assert!(copy_away.exists());

    fs::rename(&renamed, &folders.chosen).expect("rename back");
    folders.start().await;
    assert!(!copy.exists());
    assert_eq!(folders.notes(), 0);
}

/// DBB-013, DBB-014 — nor does a folder that cannot be read stop the start.
#[cfg(unix)]
#[tokio::test]
async fn dbb_014_a_start_goes_on_past_a_folder_it_cannot_read() {
    use std::os::unix::fs::PermissionsExt;
    let folders = folders();
    let copy = folders.interrupted_export();
    let allow = |mode| {
        fs::set_permissions(&folders.chosen, fs::Permissions::from_mode(mode)).expect("mode")
    };

    allow(0o000);
    folders.start().await;
    assert_eq!(folders.notes(), 1);

    allow(0o700);
    assert!(copy.exists());
    folders.start().await;
    assert!(!copy.exists());
}

#[test]
fn dbb_013_a_leftover_its_folder_no_longer_holds_is_given_up() {
    let folders = folders();
    let temp = folders.interrupted_export();
    fs::remove_file(&temp).expect("removed by hand");

    remove_leftovers(&folders.data);

    assert_eq!(folders.notes(), 0);
}

#[test]
fn dbb_013_a_leftover_that_cannot_be_removed_keeps_its_note() {
    let folders = folders();
    let temp = folders.interrupted_export();
    // A folder at that name: `remove_file` refuses it on every system.
    fs::remove_file(&temp).expect("remove");
    fs::create_dir(&temp).expect("create");

    remove_leftovers(&folders.data);

    assert_eq!(folders.notes(), 1);
}

#[test]
fn dbb_012_a_note_naming_no_temporary_file_removes_nothing() {
    let folders = folders();
    let kept = folders.chosen.join("backup.gz");
    fs::write(&kept, b"a backup").expect("write");
    ExportNote::write(&folders.data, &kept).expect("the note");

    remove_leftovers(&folders.data);

    assert!(kept.exists());
    assert_eq!(folders.notes(), 0);
}
