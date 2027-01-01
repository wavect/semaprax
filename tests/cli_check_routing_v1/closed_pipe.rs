//! A reader that closes its pipe ends a read-only command with status 1, and
//! without a panic, a report of its own or a later completion row.
use super::{fixture, INVALID, VALID};
use std::fs;
use std::io::{pipe, Read};
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn command(root: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command.args(arguments).current_dir(root);
    command
}

/// Many automatic identities, so that each report outgrows a pipe's buffer.
fn large() -> String {
    let mut source = String::from("module route.large;\n");
    let pad = "x".repeat(80);
    for index in 0..600 {
        source.push_str(&format!("fn f{index}_{pad}() -> i64 {{ 1 }}\n"));
    }
    source.push_str("@id(\"route.main\") fn main() -> i64 { 42 }\n");
    source
}

/// Read a prefix and close the pipe while the child still has rows to write.
fn closed_after_prefix(root: &Path, arguments: &[&str]) -> (Vec<u8>, Output) {
    let mut child = command(root, arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut prefix = vec![0; 360];
    let mut stdout = child.stdout.take().unwrap();
    stdout.read_exact(&mut prefix).unwrap();
    drop(stdout);
    (prefix, child.wait_with_output().unwrap())
}

/// The write end of a pipe that nobody reads.
fn closed() -> Stdio {
    let (reader, writer) = pipe().unwrap();
    drop(reader);
    writer.into()
}

#[test]
fn closed_pipe_after_a_prefix_ends_json_check_and_graph_quietly() {
    let root = fixture();
    fs::write(root.join("large.spx"), large()).unwrap();
    for arguments in [
        &["check", "large.spx", "--json"][..],
        &["graph", "large.spx"],
    ] {
        let complete = command(&root, arguments).output().unwrap();
        assert!(complete.status.success(), "{arguments:?}");
        assert!(complete.stderr.is_empty(), "{arguments:?}");
        // The child cannot have finished when its reader leaves.
        assert!(complete.stdout.len() > 128 * 1024, "{arguments:?}");
        assert!(complete.stdout.ends_with(b"}\n"), "{arguments:?}");
        let last = complete.stdout.trim_ascii_end();
        let last = last.rsplit(|byte| *byte == b'\n').next().unwrap();
        if arguments[0] == "check" {
            let row: serde_json::Value = serde_json::from_slice(last).unwrap();
            assert_eq!(row["status"], "verified");
        }

        let (prefix, lost) = closed_after_prefix(&root, arguments);
        assert!(complete.stdout.starts_with(&prefix), "{arguments:?}");
        assert_eq!(lost.status.code(), Some(1), "{arguments:?}");
        let stderr = String::from_utf8(lost.stderr).unwrap();
        assert!(stderr.is_empty(), "{arguments:?}: {stderr}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn closed_pipe_before_the_first_row_is_not_a_completed_check() {
    let root = fixture();
    fs::write(root.join("valid.spx"), VALID).unwrap();
    fs::write(root.join("invalid.spx"), INVALID).unwrap();
    for arguments in [
        &["check", "valid.spx"][..],
        &["check", "valid.spx", "--json"],
        &["check", "valid.spx", "--type-detail"],
        &["check", "valid.spx", "--lint", "--json"],
        &["check", "invalid.spx", "--json"],
        &["graph", "valid.spx"],
    ] {
        let lost = command(&root, arguments).stdout(closed()).output().unwrap();
        assert_eq!(lost.status.code(), Some(1), "{arguments:?}");
        let stderr = String::from_utf8(lost.stderr).unwrap();
        assert!(stderr.is_empty(), "{arguments:?}: {stderr}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn closed_pipe_for_text_warnings_publishes_no_verified_row() {
    let root = fixture();
    let source = "module route.warned;\nfn helper() -> i64 { 1 }\n@id(\"route.main\") fn main() -> i64 { helper() }\n";
    fs::write(root.join("warned.spx"), source).unwrap();
    let arguments = ["check", "warned.spx"];
    let complete = command(&root, &arguments).output().unwrap();
    assert!(complete.status.success());
    assert!(!complete.stderr.is_empty());
    assert!(complete.stdout.starts_with(b"verified warned.spx ("));

    let lost = command(&root, &arguments)
        .stderr(closed())
        .output()
        .unwrap();
    assert_eq!(lost.status.code(), Some(1));
    assert!(lost.stdout.is_empty());
    fs::remove_dir_all(root).unwrap();
}

/// Any other failed write is reported, unlike a closed pipe.
#[cfg(target_os = "linux")]
#[test]
fn closed_pipe_silence_does_not_cover_a_full_device() {
    let root = fixture();
    fs::write(root.join("valid.spx"), VALID).unwrap();
    for arguments in [&["check", "valid.spx"][..], &["graph", "valid.spx"]] {
        let full = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let lost = command(&root, arguments).stdout(full).output().unwrap();
        assert_eq!(lost.status.code(), Some(1), "{arguments:?}");
        let stderr = String::from_utf8(lost.stderr).unwrap();
        assert!(stderr.starts_with("error[SPX-I101]: "), "{stderr}");
        assert!(!stderr.contains("panicked"), "{stderr}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn closed_pipe_refuses_a_lost_joined_project_report() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/first-match");
    for arguments in [&["check", ".", "--json"][..], &["check", ".", "--lint"]] {
        let complete = command(&root, arguments).output().unwrap();
        assert!(complete.status.success(), "{complete:?}");
        assert!(!complete.stdout.is_empty());
        let lost = command(&root, arguments).stdout(closed()).output().unwrap();
        assert_eq!(lost.status.code(), Some(1));
        assert_eq!(lost.stderr, complete.stderr);
    }
}
