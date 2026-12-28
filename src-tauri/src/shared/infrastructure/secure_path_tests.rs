use super::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn accepts_existing_pdf_under_root() {
    let root = tempdir().expect("tempdir");
    let path = root.path().join("doc.pdf");
    fs::write(&path, b"x").unwrap();

    let canon = validate_user_path(
        path.to_str().unwrap(),
        root.path(),
        PathPolicy::ExistingFile {
            extensions: &["pdf"],
        },
    )
    .expect("should validate");
    assert!(canon.ends_with("doc.pdf"));
}

#[test]
fn rejects_path_outside_root() {
    let root = tempdir().expect("root");
    let other = tempdir().expect("other");
    let outside = other.path().join("foo.pdf");
    fs::write(&outside, b"x").unwrap();

    let err = validate_user_path(
        outside.to_str().unwrap(),
        root.path(),
        PathPolicy::ExistingFile {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::OutsideAllowedRoot));
}

#[test]
fn rejects_wrong_extension() {
    let root = tempdir().expect("root");
    let path = root.path().join("doc.txt");
    fs::write(&path, b"x").unwrap();

    let err = validate_user_path(
        path.to_str().unwrap(),
        root.path(),
        PathPolicy::ExistingFile {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::ExtensionMismatch { .. }));
}

#[test]
fn extension_check_is_case_insensitive() {
    let root = tempdir().expect("root");
    let path = root.path().join("DOC.PDF");
    fs::write(&path, b"x").unwrap();

    let canon = validate_user_path(
        path.to_str().unwrap(),
        root.path(),
        PathPolicy::ExistingFile {
            extensions: &["pdf"],
        },
    )
    .expect("should accept uppercase extension");
    assert!(canon.extension().is_some());
}

#[test]
fn rejects_directory_when_existing_file_required() {
    let root = tempdir().expect("root");
    let weird = root.path().join("dir.pdf");
    fs::create_dir(&weird).unwrap();

    let err = validate_user_path(
        weird.to_str().unwrap(),
        root.path(),
        PathPolicy::ExistingFile {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::NotRegularFile));
}

#[test]
fn rejects_traversal_via_dotdot() {
    // `../../foo.pdf` payload from inside the root. After canonicalize
    // resolves the dotdot components, the path lands outside the root
    // and OutsideAllowedRoot must fire.
    let outer = tempdir().expect("outer");
    let root = outer.path().join("root");
    fs::create_dir(&root).expect("create root");
    let inner = root.join("inner");
    fs::create_dir(&inner).expect("create inner");
    // Create a real file outside the root that the dotdot payload will
    // resolve to, so canonicalize doesn't fail with NotFound.
    let trap = outer.path().join("trap.pdf");
    fs::write(&trap, b"x").expect("write trap");
    let payload = inner.join("..").join("..").join("trap.pdf");

    let err = validate_user_path(
        payload.to_str().expect("payload utf-8"),
        &root,
        PathPolicy::ExistingFile {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::OutsideAllowedRoot));
}

#[cfg(unix)]
#[test]
fn rejects_symlink_escaping_root() {
    use std::os::unix::fs::symlink;

    let root = tempdir().expect("root");
    let outside = tempdir().expect("outside");
    let target = outside.path().join("secret.pdf");
    fs::write(&target, b"secret").expect("write target");
    let link = root.path().join("innocent.pdf");
    symlink(&target, &link).expect("create symlink");

    let err = validate_user_path(
        link.to_str().expect("link utf-8"),
        root.path(),
        PathPolicy::ExistingFile {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::OutsideAllowedRoot));
}

#[cfg(unix)]
#[test]
fn rejects_write_when_parent_is_symlink_to_outside() {
    use std::os::unix::fs::symlink;

    let root = tempdir().expect("root");
    let outside = tempdir().expect("outside");
    let link_parent = root.path().join("escape");
    symlink(outside.path(), &link_parent).expect("create symlink");
    let payload = link_parent.join("evil.pdf");

    let err = validate_user_path(
        payload.to_str().expect("payload utf-8"),
        root.path(),
        PathPolicy::NewFileInExistingDir {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::OutsideAllowedRoot));
}

#[cfg(unix)]
#[test]
fn test_dgr_023_debt_044_new_file_destination_symlink_is_refused() {
    use std::os::unix::fs::symlink;

    let root = tempdir().expect("root");
    let target = root.path().join("elsewhere.gz");
    std::fs::write(&target, "kept").expect("write target");
    let dangling = root.path().join("nowhere.gz");
    for (name, points_at) in [("backup.gz", &target), ("other.gz", &dangling)] {
        let link = root.path().join(name);
        symlink(points_at, &link).expect("create symlink");

        let err = validate_user_path(
            link.to_str().expect("link utf-8"),
            root.path(),
            PathPolicy::NewFileInExistingDir {
                extensions: &["gz"],
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, PathValidationError::SymlinkAtDestination),
            "{name}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(&target).expect("read target"),
        "kept"
    );
}

#[test]
fn test_dgr_023_new_file_destination_existing_regular_file_is_accepted() {
    let root = tempdir().expect("root");
    let existing = root.path().join("report.txt");
    std::fs::write(&existing, "old").expect("write file");

    let canon = validate_user_path(
        existing.to_str().expect("path utf-8"),
        root.path(),
        PathPolicy::NewFileInExistingDir {
            extensions: &["txt"],
        },
    )
    .expect("an existing regular file is replaced, as the save dialog asked");
    assert!(canon.ends_with("report.txt"));
}

#[test]
fn new_file_in_existing_dir_accepts_nonexistent_leaf() {
    let root = tempdir().expect("root");
    let path = root.path().join("new-output.pdf");

    let canon = validate_user_path(
        path.to_str().unwrap(),
        root.path(),
        PathPolicy::NewFileInExistingDir {
            extensions: &["pdf"],
        },
    )
    .expect("should validate non-existent leaf when parent exists");
    assert!(canon.ends_with("new-output.pdf"));
}

#[test]
fn new_file_rejects_when_parent_dir_missing() {
    let root = tempdir().expect("root");
    let path = root.path().join("nonexistent-subdir").join("out.pdf");

    let err = validate_user_path(
        path.to_str().unwrap(),
        root.path(),
        PathPolicy::NewFileInExistingDir {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::Canonicalize(_)));
}

#[test]
fn new_file_rejects_parent_outside_root() {
    let root = tempdir().expect("root");
    let other = tempdir().expect("other");
    let path = other.path().join("escape.pdf");

    let err = validate_user_path(
        path.to_str().unwrap(),
        root.path(),
        PathPolicy::NewFileInExistingDir {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::OutsideAllowedRoot));
}

#[test]
fn new_file_rejects_wrong_extension() {
    let root = tempdir().expect("root");
    let path = root.path().join("output.txt");

    let err = validate_user_path(
        path.to_str().unwrap(),
        root.path(),
        PathPolicy::NewFileInExistingDir {
            extensions: &["pdf"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::ExtensionMismatch { .. }));
}

// DGR-023
#[test]
fn test_validate_path_inside_the_app_data_dir_is_refused() {
    let root = tempdir().expect("root");
    let app_data = root.path().join("app-data");
    fs::create_dir(&app_data).unwrap();
    let refused = fs::canonicalize(&app_data).unwrap();

    let err = validate(
        &app_data.join("backup.gz"),
        Some(root.path()),
        std::slice::from_ref(&refused),
        PathPolicy::NewFileInExistingDir {
            extensions: &["gz"],
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathValidationError::InsideAppData), "{err:?}");

    let beside = root.path().join("backup.gz");
    validate(
        &beside,
        Some(root.path()),
        std::slice::from_ref(&refused),
        PathPolicy::NewFileInExistingDir {
            extensions: &["gz"],
        },
    )
    .expect("a path beside the app data dir is accepted");
}

// The only test that records the directory: the record is once per process.
#[test]
fn test_validate_user_path_refuses_the_directory_recorded_at_startup() {
    let root = tempdir().expect("root");
    let app_data = root.path().join("app-data");
    fs::create_dir(&app_data).unwrap();

    refuse_app_dirs(&[&app_data]);
    let err = validate_user_path(
        app_data.join("report.txt").to_str().unwrap(),
        root.path(),
        PathPolicy::NewFileInExistingDir {
            extensions: &["txt"],
        },
    )
    .unwrap_err();

    assert!(matches!(err, PathValidationError::InsideAppData), "{err:?}");
}

// DGR-027
#[test]
fn test_write_replacing_existing_file_is_replaced_and_no_temp_is_left() {
    let dir = tempdir().expect("dir");
    let dest = dir.path().join("report.txt");
    fs::write(&dest, b"old").unwrap();

    write_replacing(&dest, |f| io::Write::write_all(f, b"new")).expect("written");

    assert_eq!(fs::read(&dest).unwrap(), b"new");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&dest).unwrap().permissions())
            & 0o777,
        0o600
    );
}

// DGR-027
#[test]
fn test_write_replacing_failed_write_keeps_the_destination_and_removes_the_temp() {
    let dir = tempdir().expect("dir");
    let dest = dir.path().join("report.txt");
    fs::write(&dest, b"old").unwrap();

    let err = write_replacing(&dest, |_| Err(io::Error::other("refused"))).unwrap_err();

    assert_eq!(err.to_string(), "refused");
    assert_eq!(fs::read(&dest).unwrap(), b"old");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

// DGR-027
#[cfg(unix)]
#[test]
fn test_write_replacing_link_at_destination_is_replaced_and_its_target_untouched() {
    let dir = tempdir().expect("dir");
    let target = dir.path().join("target.txt");
    fs::write(&target, b"kept").unwrap();
    let dest = dir.path().join("report.txt");
    std::os::unix::fs::symlink(&target, &dest).unwrap();

    write_replacing(&dest, |f| io::Write::write_all(f, b"new")).expect("written");

    assert_eq!(fs::read(&target).unwrap(), b"kept");
    assert!(!fs::symlink_metadata(&dest)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read(&dest).unwrap(), b"new");
}

// DBB-015 — a disk plugged in is outside the user's folder.
#[test]
fn dbb_015_a_picked_file_has_no_root() {
    let disk = tempdir().expect("disk");
    let picked = disk.path().join("backup.gz");

    let policy = PathPolicy::NewFileInExistingDir {
        extensions: &["gz"],
    };
    let validated = validate_picked_path(&picked, policy).expect("accepted");

    assert_eq!(
        validated,
        disk.path().canonicalize().unwrap().join("backup.gz")
    );
}

// DBB-015
#[test]
fn dbb_015_the_app_folder_and_those_inside_are_refused_for_the_backups() {
    let root = tempdir().expect("root");
    let app_data = root.path().join("app");
    let inside = app_data.join("logs");
    fs::create_dir_all(&inside).unwrap();
    let app_dirs = [app_data.canonicalize().unwrap()];

    for refused in [&app_data, &inside] {
        let answer = refuse_inside(refused, &app_dirs);
        assert!(
            matches!(answer, Err(PathValidationError::InsideAppData)),
            "{answer:?}"
        );
    }
    assert!(refuse_inside(root.path(), &app_dirs).is_ok());
    assert!(refuse_inside(&root.path().join("unplugged"), &app_dirs).is_ok());
}
