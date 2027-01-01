use super::{remove_entries, write_new, Stage};
use std::os::unix::fs::DirBuilderExt as _;

#[test]
fn package_command_upgrade_interrupted_before_the_exchange_keeps_the_old_directory() {
    let root = std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("semaprax-stage-exchange-{}", std::process::id()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .unwrap();
    let live = root.join("tool");

    assert!(Stage::replacing(&live).is_err());
    let first = Stage::new(&live).unwrap();
    write_new(&first.path().join("tool"), b"old", 0o700).unwrap();
    first.publish().unwrap();
    assert!(Stage::new(&live).is_err());

    // A process that dies runs no destructor.
    let dead = Stage::replacing(&live).unwrap();
    let leftover = dead.path().to_owned();
    write_new(&leftover.join("tool"), b"partial", 0o700).unwrap();
    std::mem::forget(dead);
    assert_eq!(std::fs::read(live.join("tool")).unwrap(), b"old");

    let next = Stage::replacing(&live).unwrap();
    write_new(&next.path().join("tool"), b"new", 0o700).unwrap();
    let displaced = next.exchange().unwrap();
    assert_eq!(std::fs::read(live.join("tool")).unwrap(), b"new");
    assert_eq!(std::fs::read(displaced.join("tool")).unwrap(), b"old");
    assert!(remove_entries(&displaced, &["tool"]).unwrap());
    assert!(leftover.join("tool").is_file());

    // A directory that was replaced since the stage began is not displaced.
    let stale = Stage::replacing(&live).unwrap();
    std::fs::rename(&live, root.join("moved")).unwrap();
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&live)
        .unwrap();
    std::fs::write(live.join("note"), b"keep").unwrap();
    assert!(stale.exchange().is_err());
    assert!(!remove_entries(&live, &["tool"]).unwrap());
    assert_eq!(std::fs::read(live.join("note")).unwrap(), b"keep");

    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn package_command_stage_sets_exact_mode_under_restrictive_umask() {
    use std::os::unix::fs::PermissionsExt;
    const CHILD: &str = "SEMAPRAX_COMMAND_MODE_TEST_ROOT";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = std::path::PathBuf::from(root);
        let stage = Stage::new(&root.join("tool")).unwrap();
        let file = stage.path().join("tool");
        write_new(&file, b"program", 0o700).unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o7777,
            0o700
        );
        return;
    }
    let root = std::env::temp_dir().join(format!("semaprax-stage-umask-{}", std::process::id()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .unwrap();
    let output = std::process::Command::new("/bin/sh")
        .args(["-c", "umask 0100; exec \"$@\"", "sh"])
        .arg(std::env::current_exe().unwrap())
        .args([
            "package_command_stage_sets_exact_mode_under_restrictive_umask",
            "--nocapture",
        ])
        .env(CHILD, &root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_dir_all(root).unwrap();
}
