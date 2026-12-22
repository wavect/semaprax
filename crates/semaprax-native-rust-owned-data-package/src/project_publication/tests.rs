//! Physical namespace-race evidence. Hooks never exist in production builds.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static SERIAL: AtomicU64 = AtomicU64::new(0);
const FILES: [(&str, &[u8]); 7] = [
    ("README.md", b"readme\n"),
    ("AGENTS.md", b"agents\n"),
    ("semaprax.toml", b"manifest\n"),
    ("src/app.spx", b"app\n"),
    ("src/core.spx", b"core\n"),
    ("src/tests.spx", b"tests\n"),
    (".gitignore", b"ignore\n"),
];
const LIBRARY_FILES: [(&str, &[u8]); 7] = [
    ("README.md", b"readme\n"),
    ("AGENTS.md", b"agents\n"),
    ("semaprax.toml", b"manifest\n"),
    ("src/examples.spx", b"examples\n"),
    ("src/lib.spx", b"library\n"),
    ("src/tests.spx", b"tests\n"),
    (".gitignore", b"ignore\n"),
];
const SERVICE_FILES: [(&str, &[u8]); 10] = [
    ("README.md", b"readme\n"),
    ("AGENTS.md", b"agents\n"),
    ("semaprax.toml", b"manifest\n"),
    ("src/app.spx", b"app\n"),
    ("src/core.spx", b"core\n"),
    ("src/tests.spx", b"tests\n"),
    ("service-config.schema.json", b"schema\n"),
    ("service.config.json", b"config\n"),
    ("service-host-adapter-request.json", b"request\n"),
    (".gitignore", b"ignore\n"),
];
const SOURCE_COMMAND_FILE_TEXT_FILES: [(&str, &[u8]); 7] = [
    ("README.md", b"readme\n"),
    ("AGENTS.md", b"agents\n"),
    ("semaprax.toml", b"manifest\n"),
    ("src/app.spx", b"app\n"),
    ("src/tests.spx", b"tests\n"),
    ("digits", b"999\n"),
    (".gitignore", b"ignore\n"),
];

#[test]
fn stage_and_output_collision_rejects_before_creating_children() {
    for output in ["stage", "STAGE"] {
        let root = fixture();
        assert!(matches!(
            NewProjectAuthority::create(&root, OsStr::new(output), OsStr::new("stage")),
            Err(NewProjectAuthorityError::Invalid)
        ));
        assert!(names(&root).is_empty());
        fs::create_dir(root.join(output)).unwrap();
        assert!(matches!(
            NewProjectAuthority::create(&root, OsStr::new(output), OsStr::new("stage")),
            Err(NewProjectAuthorityError::Exists)
        ));
        assert_eq!(names(&root), [OsString::from(output)]);
        assert!(names(&root.join(output)).is_empty());
        fs::remove_dir(root.join(output)).unwrap();
        fs::remove_dir(root).unwrap();
    }
}

fn fixture() -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "semaprax-new-binding-{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&path).unwrap();
    path.canonicalize().unwrap()
}

fn authority(parent: &Path) -> NewProjectAuthority {
    let mut authority =
        NewProjectAuthority::create(parent, OsStr::new("project"), OsStr::new("stage")).unwrap();
    for (path, bytes) in FILES {
        authority.write(path, bytes).unwrap();
    }
    authority
}

fn names(path: &Path) -> Vec<OsString> {
    let metadata = fs::symlink_metadata(path).unwrap();
    assert!(metadata.is_dir() && !metadata.file_type().is_symlink());
    assert_no_reparse(&metadata);
    let mut names = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn remove_file(path: &Path, bytes: &[u8]) {
    let metadata = fs::symlink_metadata(path).unwrap();
    assert!(metadata.is_file() && !metadata.file_type().is_symlink());
    assert_no_reparse(&metadata);
    assert_eq!(fs::read(path).unwrap(), bytes);
    fs::remove_file(path).unwrap();
}

fn assert_project(path: &Path) {
    assert_eq!(
        names(path),
        [
            ".gitignore",
            "AGENTS.md",
            "README.md",
            "semaprax.toml",
            "src"
        ]
    );
    assert_eq!(
        names(&path.join("src")),
        ["app.spx", "core.spx", "tests.spx"]
    );
    for (relative, bytes) in FILES {
        let file = path.join(relative);
        let metadata = fs::symlink_metadata(&file).unwrap();
        assert!(metadata.is_file() && !metadata.file_type().is_symlink());
        assert_no_reparse(&metadata);
        assert_eq!(fs::read(file).unwrap(), bytes);
    }
}

fn assert_no_reparse(metadata: &fs::Metadata) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        assert_eq!(metadata.file_attributes() & 0x400, 0);
    }
    #[cfg(not(windows))]
    let _ = metadata;
}

fn remove_project(path: &Path) {
    assert_project(path);
    for (relative, bytes) in FILES {
        remove_file(&path.join(relative), bytes);
    }
    fs::remove_dir(path.join("src")).unwrap();
    fs::remove_dir(path).unwrap();
}

#[test]
fn published_tree_binds_the_original_parent_and_output() {
    let root = fixture();
    let mut authority = authority(&root);
    authority.publish_and_verify(&FILES).unwrap();
    assert!(authority.published);
    drop(authority);
    assert_eq!(names(&root), ["project"]);
    remove_project(&root.join("project"));
    fs::remove_dir(root).unwrap();
}

#[test]
fn library_inventory_is_closed_and_published_through_the_same_authority() {
    let root = fixture();
    let mut authority =
        NewProjectAuthority::create_library(&root, OsStr::new("library"), OsStr::new("stage"))
            .unwrap();
    assert_eq!(
        authority.write("src/app.spx", b"foreign\n"),
        Err(NewProjectAuthorityError::Invalid)
    );
    for (path, bytes) in LIBRARY_FILES {
        authority.write(path, bytes).unwrap();
    }
    authority.publish_and_verify(&LIBRARY_FILES).unwrap();
    drop(authority);
    assert_eq!(names(&root), ["library"]);
    assert_eq!(
        names(&root.join("library/src")),
        ["examples.spx", "lib.spx", "tests.spx"]
    );
    for (relative, bytes) in LIBRARY_FILES {
        remove_file(&root.join("library").join(relative), bytes);
    }
    fs::remove_dir(root.join("library/src")).unwrap();
    fs::remove_dir(root.join("library")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn service_inventory_holds_all_nine_files_through_publication() {
    let root = fixture();
    let mut authority =
        NewProjectAuthority::create_service(&root, OsStr::new("service"), OsStr::new("stage"))
            .unwrap();
    assert_eq!(
        authority.write("src/lib.spx", b"foreign\n"),
        Err(NewProjectAuthorityError::Invalid)
    );
    for (path, bytes) in SERVICE_FILES {
        authority.write(path, bytes).unwrap();
    }
    assert_eq!(
        authority.authenticate(&SERVICE_FILES[..8]),
        Err(NewProjectAuthorityError::Invalid)
    );
    fs::write(root.join("stage/foreign.json"), b"foreign\n").unwrap();
    assert_eq!(
        authority.authenticate(&SERVICE_FILES),
        Err(NewProjectAuthorityError::Changed)
    );
    fs::remove_file(root.join("stage/foreign.json")).unwrap();
    authority.authenticate(&SERVICE_FILES).unwrap();
    authority.publish_and_verify(&SERVICE_FILES).unwrap();
    drop(authority);
    assert_eq!(names(&root), ["service"]);
    assert_eq!(
        names(&root.join("service")),
        [
            ".gitignore",
            "AGENTS.md",
            "README.md",
            "semaprax.toml",
            "service-config.schema.json",
            "service-host-adapter-request.json",
            "service.config.json",
            "src",
        ]
    );
    for (relative, bytes) in SERVICE_FILES {
        remove_file(&root.join("service").join(relative), bytes);
    }
    fs::remove_dir(root.join("service/src")).unwrap();
    fs::remove_dir(root.join("service")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn service_partial_stage_drop_removes_only_its_owned_files() {
    let root = fixture();
    let mut authority =
        NewProjectAuthority::create_service(&root, OsStr::new("service"), OsStr::new("stage"))
            .unwrap();
    authority.write("README.md", b"readme\n").unwrap();
    authority.write("AGENTS.md", b"agents\n").unwrap();
    drop(authority);
    assert!(names(&root).is_empty());
    fs::remove_dir(root).unwrap();
}

#[test]
fn source_command_file_text_inventory_publishes_exactly() {
    let root = fixture();
    let mut authority = NewProjectAuthority::create_source_command_file_text(
        &root,
        OsStr::new("command"),
        OsStr::new("stage"),
    )
    .unwrap();
    assert_eq!(
        authority.write("src/core.spx", b"foreign\n"),
        Err(NewProjectAuthorityError::Invalid)
    );
    for (path, bytes) in SOURCE_COMMAND_FILE_TEXT_FILES {
        authority.write(path, bytes).unwrap();
    }
    authority
        .publish_and_verify(&SOURCE_COMMAND_FILE_TEXT_FILES)
        .unwrap();
    drop(authority);
    assert_eq!(names(&root), ["command"]);
    assert_eq!(
        names(&root.join("command")),
        [
            ".gitignore",
            "AGENTS.md",
            "README.md",
            "digits",
            "semaprax.toml",
            "src"
        ]
    );
    assert_eq!(names(&root.join("command/src")), ["app.spx", "tests.spx"]);
    for (relative, bytes) in SOURCE_COMMAND_FILE_TEXT_FILES {
        remove_file(&root.join("command").join(relative), bytes);
    }
    fs::remove_dir(root.join("command/src")).unwrap();
    fs::remove_dir(root.join("command")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn source_command_file_text_foreign_file_prevents_cleanup_adoption() {
    let root = fixture();
    let mut authority = NewProjectAuthority::create_source_command_file_text(
        &root,
        OsStr::new("command"),
        OsStr::new("stage"),
    )
    .unwrap();
    for (path, bytes) in SOURCE_COMMAND_FILE_TEXT_FILES {
        authority.write(path, bytes).unwrap();
    }
    fs::write(root.join("stage/src/foreign.spx"), b"foreign\n").unwrap();
    assert_eq!(
        authority.authenticate(&SOURCE_COMMAND_FILE_TEXT_FILES),
        Err(NewProjectAuthorityError::Changed)
    );
    drop(authority);
    assert_eq!(names(&root), ["stage"]);
    assert_eq!(
        names(&root.join("stage/src")),
        ["app.spx", "foreign.spx", "tests.spx"]
    );
    for (relative, bytes) in SOURCE_COMMAND_FILE_TEXT_FILES {
        remove_file(&root.join("stage").join(relative), bytes);
    }
    remove_file(&root.join("stage/src/foreign.spx"), b"foreign\n");
    fs::remove_dir(root.join("stage/src")).unwrap();
    fs::remove_dir(root.join("stage")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn source_command_file_text_partial_stage_drop_removes_only_owned_entries() {
    // Prepared inventories require an ordered prefix in each directory.
    // Exercise every interrupted prefix of the ordinary scaffold write order.
    for prefix in 0..=SOURCE_COMMAND_FILE_TEXT_FILES.len() {
        let root = fixture();
        let mut authority = NewProjectAuthority::create_source_command_file_text(
            &root,
            OsStr::new("command"),
            OsStr::new("stage"),
        )
        .unwrap();
        for (path, bytes) in &SOURCE_COMMAND_FILE_TEXT_FILES[..prefix] {
            authority.write(path, bytes).unwrap();
        }
        drop(authority);
        assert!(names(&root).is_empty(), "interrupted prefix {prefix}");
        fs::remove_dir(root).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn post_rename_output_displacement_is_changed_without_rollback() {
    for replace in [false, true] {
        let root = fixture();
        let mut authority = authority(&root);
        let target = root.clone();
        authority.after_rename = Some(Box::new(move || {
            fs::rename(target.join("project"), target.join("displaced")).unwrap();
            if replace {
                fs::create_dir(target.join("project")).unwrap();
                fs::write(target.join("project/foreign"), b"foreign\n").unwrap();
            }
        }));
        assert_eq!(
            authority.publish_and_verify(&FILES),
            Err(NewProjectAuthorityError::Changed)
        );
        assert!(authority.published);
        drop(authority);
        assert_project(&root.join("displaced"));
        if replace {
            assert_eq!(names(&root), ["displaced", "project"]);
            assert_eq!(names(&root.join("project")), ["foreign"]);
            remove_file(&root.join("project/foreign"), b"foreign\n");
            fs::remove_dir(root.join("project")).unwrap();
        } else {
            assert_eq!(names(&root), ["displaced"]);
        }
        remove_project(&root.join("displaced"));
        fs::remove_dir(root).unwrap();
    }
}

#[test]
fn post_rename_unwind_cannot_recover_staging_cleanup_authority() {
    let root = fixture();
    let mut authority = authority(&root);
    authority.after_rename = Some(Box::new(|| panic!("after publication")));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        authority.publish_and_verify(&FILES).unwrap();
    }));
    assert!(outcome.is_err());
    assert_eq!(names(&root), ["project"]);
    remove_project(&root.join("project"));
    fs::remove_dir(root).unwrap();
}

#[cfg(unix)]
#[test]
fn post_rename_parent_displacement_is_changed_without_rollback() {
    let root = fixture();
    let parent = root.join("parent");
    fs::create_dir(&parent).unwrap();
    let mut authority = authority(&parent);
    let target = root.clone();
    authority.after_rename = Some(Box::new(move || {
        fs::rename(target.join("parent"), target.join("displaced")).unwrap();
        fs::create_dir(target.join("parent")).unwrap();
        fs::write(target.join("parent/foreign"), b"foreign\n").unwrap();
    }));
    assert_eq!(
        authority.publish_and_verify(&FILES),
        Err(NewProjectAuthorityError::Changed)
    );
    assert!(authority.published);
    drop(authority);
    assert_eq!(names(&root), ["displaced", "parent"]);
    assert_eq!(names(&root.join("displaced")), ["project"]);
    assert_project(&root.join("displaced/project"));
    assert_eq!(names(&parent), ["foreign"]);
    remove_file(&parent.join("foreign"), b"foreign\n");
    fs::remove_dir(parent).unwrap();
    remove_project(&root.join("displaced/project"));
    fs::remove_dir(root.join("displaced")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn partial_untracked_stage_is_not_adopted_for_cleanup() {
    let root = fixture();
    let mut authority =
        NewProjectAuthority::create(&root, OsStr::new("project"), OsStr::new("stage")).unwrap();
    authority.write("README.md", FILES[0].1).unwrap();
    fs::write(root.join("stage/src/foreign"), b"foreign\n").unwrap();
    assert_eq!(
        authority.publish_and_verify(&FILES),
        Err(NewProjectAuthorityError::Changed)
    );
    assert!(!authority.published);
    drop(authority);
    assert_eq!(names(&root), ["stage"]);
    assert_eq!(names(&root.join("stage")), ["README.md", "src"]);
    assert_eq!(names(&root.join("stage/src")), ["foreign"]);
    remove_file(&root.join("stage/README.md"), FILES[0].1);
    remove_file(&root.join("stage/src/foreign"), b"foreign\n");
    fs::remove_dir(root.join("stage/src")).unwrap();
    fs::remove_dir(root.join("stage")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[cfg(unix)]
#[test]
fn failed_publish_does_not_adopt_replacement_source_for_cleanup() {
    use std::os::unix::fs::MetadataExt;

    let identity = |file: &fs::File| {
        let metadata = file.metadata().unwrap();
        (metadata.dev(), metadata.ino())
    };
    let path_identity = |path: &Path| {
        let metadata = fs::symlink_metadata(path).unwrap();
        (metadata.dev(), metadata.ino())
    };
    let root = fixture();
    eprintln!("new-project replacement-source fixture: {}", root.display());
    let mut authority = authority(&root);
    let stage = root.join("stage");
    let replacement = root.join("replacement-source");
    let output_seed = root.join("output-seed");
    let displaced = root.join("displaced-source");
    let output = root.join("project");
    fs::create_dir(&replacement).unwrap();
    fs::create_dir(&output_seed).unwrap();
    fs::write(output_seed.join("foreign"), b"foreign output\n").unwrap();

    // Retain independent directory pins throughout the test. Matching file
    // identities cannot make the separately created replacement directory ours.
    let original_pin = fs::File::open(stage.join("src")).unwrap();
    let stage_pin = fs::File::open(&stage).unwrap();
    let replacement_pin = fs::File::open(&replacement).unwrap();
    let output_pin = fs::File::open(&output_seed).unwrap();
    assert_ne!(identity(&original_pin), identity(&replacement_pin));
    let source_identities = ["app.spx", "core.spx", "tests.spx"]
        .map(|name| path_identity(&stage.join("src").join(name)));
    let target = root.clone();
    authority.before_rename = Some(Box::new(move || {
        fs::rename(target.join("stage/src"), target.join("displaced-source")).unwrap();
        for name in ["app.spx", "core.spx", "tests.spx"] {
            fs::rename(
                target.join("displaced-source").join(name),
                target.join("replacement-source").join(name),
            )
            .unwrap();
        }
        fs::rename(target.join("replacement-source"), target.join("stage/src")).unwrap();
        fs::rename(target.join("output-seed"), target.join("project")).unwrap();
    }));

    assert_eq!(
        authority.publish_and_verify(&FILES),
        Err(NewProjectAuthorityError::Exists)
    );
    assert!(!authority.published);
    // The original tracked files really are inside the independently created
    // replacement. No forged/copy-only file can explain the cleanup rejection.
    for (name, expected) in ["app.spx", "core.spx", "tests.spx"]
        .into_iter()
        .zip(source_identities)
    {
        assert_eq!(path_identity(&stage.join("src").join(name)), expected);
    }
    drop(authority);

    // Assertion failure intentionally retains this printed fixture for review.
    // Cleanup below is allowed only after exact identities/inventories/bytes.
    assert_eq!(names(&root), ["displaced-source", "project", "stage"]);
    assert_eq!(path_identity(&stage), identity(&stage_pin));
    assert_eq!(
        path_identity(&stage.join("src")),
        identity(&replacement_pin)
    );
    assert_eq!(path_identity(&displaced), identity(&original_pin));
    assert_eq!(path_identity(&output), identity(&output_pin));
    assert_project(&stage);
    assert!(names(&displaced).is_empty());
    assert_eq!(names(&output), ["foreign"]);
    assert_eq!(
        fs::read(output.join("foreign")).unwrap(),
        b"foreign output\n"
    );
    for (name, expected) in ["app.spx", "core.spx", "tests.spx"]
        .into_iter()
        .zip(source_identities)
    {
        assert_eq!(path_identity(&stage.join("src").join(name)), expected);
    }
    remove_project(&stage);
    remove_file(&output.join("foreign"), b"foreign output\n");
    fs::remove_dir(output).unwrap();
    fs::remove_dir(displaced).unwrap();
    assert!(names(&root).is_empty());
    fs::remove_dir(root).unwrap();
}

#[test]
fn failed_publish_retains_inert_stage_and_cannot_retry_publication() {
    let root = fixture();
    let mut authority = authority(&root);
    let target = root.clone();
    authority.before_rename = Some(Box::new(move || {
        fs::create_dir(target.join("project")).unwrap();
        fs::write(target.join("project/foreign"), b"collision\n").unwrap();
    }));
    assert_eq!(
        authority.publish_and_verify(&FILES),
        Err(NewProjectAuthorityError::Exists)
    );
    assert!(!authority.published);
    assert!(authority.source.is_none());
    assert_project(&root.join("stage"));
    assert_eq!(names(&root.join("project")), ["foreign"]);
    assert_eq!(
        authority.publish_and_verify(&FILES),
        Err(NewProjectAuthorityError::Changed)
    );
    assert!(!authority.published);
    assert!(authority.source.is_none());
    drop(authority);
    assert_eq!(names(&root), ["project", "stage"]);
    assert_project(&root.join("stage"));
    assert_eq!(names(&root.join("project")), ["foreign"]);
    remove_file(&root.join("project/foreign"), b"collision\n");
    fs::remove_dir(root.join("project")).unwrap();
    remove_project(&root.join("stage"));
    assert!(names(&root).is_empty());
    fs::remove_dir(root).unwrap();
}

#[cfg(unix)]
#[test]
fn failed_publish_preserves_exists_when_source_is_missing_or_a_link() {
    for link in [false, true] {
        let root = fixture();
        let mut authority = authority(&root);
        let stage = root.join("stage");
        let displaced = root.join("displaced-source");
        let foreign = root.join("foreign-source");
        fs::create_dir(&foreign).unwrap();
        fs::write(foreign.join("sentinel"), b"foreign source\n").unwrap();
        let target = root.clone();
        authority.before_rename = Some(Box::new(move || {
            fs::rename(target.join("stage/src"), target.join("displaced-source")).unwrap();
            if link {
                std::os::unix::fs::symlink(target.join("foreign-source"), target.join("stage/src"))
                    .unwrap();
            }
            fs::create_dir(target.join("project")).unwrap();
            fs::write(target.join("project/foreign"), b"collision\n").unwrap();
        }));
        // Failed source reopen would select Changed and hide this actual
        // collision. Publication failure must instead end the operation first.
        assert_eq!(
            authority.publish_and_verify(&FILES),
            Err(NewProjectAuthorityError::Exists)
        );
        assert!(!authority.published);
        assert!(authority.source.is_none());
        assert_eq!(
            authority.publish_and_verify(&FILES),
            Err(NewProjectAuthorityError::Changed)
        );
        drop(authority);
        assert_eq!(
            names(&root),
            ["displaced-source", "foreign-source", "project", "stage"]
        );
        assert_eq!(names(&displaced), ["app.spx", "core.spx", "tests.spx"]);
        assert_eq!(names(&foreign), ["sentinel"]);
        assert_eq!(names(&root.join("project")), ["foreign"]);
        if link {
            assert_eq!(
                names(&stage),
                [
                    ".gitignore",
                    "AGENTS.md",
                    "README.md",
                    "semaprax.toml",
                    "src"
                ]
            );
            assert!(fs::symlink_metadata(stage.join("src"))
                .unwrap()
                .file_type()
                .is_symlink());
            assert_eq!(fs::read_link(stage.join("src")).unwrap(), foreign);
            fs::remove_file(stage.join("src")).unwrap();
        } else {
            assert_eq!(
                names(&stage),
                [".gitignore", "AGENTS.md", "README.md", "semaprax.toml"]
            );
            assert_eq!(
                fs::symlink_metadata(stage.join("src")).unwrap_err().kind(),
                std::io::ErrorKind::NotFound
            );
        }
        for (path, bytes) in FILES[..3].iter().chain(&FILES[6..]).copied() {
            remove_file(&stage.join(path), bytes);
        }
        remove_file(&displaced.join("app.spx"), FILES[3].1);
        remove_file(&displaced.join("core.spx"), FILES[4].1);
        remove_file(&displaced.join("tests.spx"), FILES[5].1);
        remove_file(&foreign.join("sentinel"), b"foreign source\n");
        remove_file(&root.join("project/foreign"), b"collision\n");
        for directory in [&stage, &displaced, &foreign, &root.join("project")] {
            assert!(names(directory).is_empty());
            fs::remove_dir(directory).unwrap();
        }
        assert!(names(&root).is_empty());
        fs::remove_dir(root).unwrap();
    }
}
