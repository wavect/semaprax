//! Terminal-path regressions for every consumer of the shared `FrameReader`:
//! an oversized request is rejected with one bounded error and the session
//! ends without another read, so no LF or EOF from the client is needed.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use super::config::ServerConfig;
use super::{selected_law, selected_law_mcp, session};

const CAP: usize = 64;
static SERIAL: AtomicU64 = AtomicU64::new(0);

/// One cap-plus-one chunk with a trailing executable request, then a
/// sentinel error on every further read, standing in for an input pipe the
/// malformed client keeps open.
struct OpenPipe {
    chunk: Vec<u8>,
    offset: usize,
    reads: usize,
}

impl OpenPipe {
    fn new() -> Self {
        let mut chunk = vec![b'x'; CAP + 1];
        chunk.extend_from_slice(b"\n{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"shutdown\"}\n");
        Self {
            chunk,
            offset: 0,
            reads: 0,
        }
    }
}

impl Read for OpenPipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let available = self.fill_buf()?;
        let count = available.len().min(buffer.len());
        buffer[..count].copy_from_slice(&available[..count]);
        self.consume(count);
        Ok(count)
    }
}

impl BufRead for OpenPipe {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.reads += 1;
        if self.reads > 1 {
            return Err(io::Error::other("sentinel: blocked on rejected input"));
        }
        Ok(&self.chunk[self.offset..])
    }

    fn consume(&mut self, amount: usize) {
        self.offset += amount;
    }
}

fn parse(arguments: &[&str]) -> ServerConfig {
    ServerConfig::parse(arguments.iter().map(OsString::from)).unwrap()
}

/// Exactly one bounded parse error; the trailing request never executed.
fn assert_single_rejection(output: &[u8], message: &str, pipe: &OpenPipe) {
    assert_eq!(pipe.reads, 1, "rejection waited for LF or EOF");
    assert!(pipe.offset <= CAP + 1, "consumed past the delivered frame");
    let text = std::str::from_utf8(output).unwrap();
    let lines = text.split_terminator('\n').collect::<Vec<_>>();
    assert_eq!(lines.len(), 1, "{text}");
    let response: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(response["id"], Value::Null);
    assert_eq!(response["error"]["code"], -32700);
    assert_eq!(response["error"]["message"], message);
}

struct FixtureRoot {
    path: PathBuf,
}

impl FixtureRoot {
    fn new() -> Self {
        Self::create_in(&std::env::temp_dir().canonicalize().unwrap(), &SERIAL)
    }

    fn candidate(parent: &Path, serial: u64) -> PathBuf {
        parent.join(format!(
            "semaprax-project-transport-oversize-{}-{serial}",
            std::process::id()
        ))
    }

    fn create_in(parent: &Path, serial: &AtomicU64) -> Self {
        loop {
            let path = Self::candidate(parent, serial.fetch_add(1, Ordering::Relaxed));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self { path },
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create fixture root {}: {error}", path.display()),
            }
        }
    }
}

impl Drop for FixtureRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct Fixture(FixtureRoot);

impl Fixture {
    fn new() -> Self {
        let root = FixtureRoot::new();
        std::fs::create_dir(root.path.join("src")).unwrap();
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
        for path in [
            "semaprax.toml",
            "src/app.spx",
            "src/core.spx",
            "src/tests.spx",
        ] {
            std::fs::copy(example.join(path), root.path.join(path)).unwrap();
        }
        Self(root)
    }

    fn manifest(&self) -> String {
        self.0
            .path
            .join("semaprax.toml")
            .to_str()
            .unwrap()
            .to_owned()
    }

    fn inventory(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn visit(path: &Path, facts: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(path).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    visit(&entry.path(), facts);
                } else {
                    facts.insert(entry.path(), std::fs::read(entry.path()).unwrap());
                }
            }
        }
        let mut facts = BTreeMap::new();
        visit(&self.0.path, &mut facts);
        facts
    }
}

#[test]
fn fixture_root_skips_stale_entries_and_cleans_only_its_directory() {
    let parent = FixtureRoot::new();
    let stale_dir = FixtureRoot::candidate(&parent.path, 0);
    std::fs::create_dir(&stale_dir).unwrap();
    let marker = stale_dir.join("keep");
    std::fs::write(&marker, b"prior directory contents").unwrap();
    let stale_file = FixtureRoot::candidate(&parent.path, 1);
    std::fs::write(&stale_file, b"prior file contents").unwrap();

    let root = FixtureRoot::create_in(&parent.path, &AtomicU64::new(0));
    let fresh_path = root.path.clone();
    assert_eq!(fresh_path, FixtureRoot::candidate(&parent.path, 2));
    assert!(fresh_path.is_dir());
    drop(root);

    assert!(!fresh_path.exists());
    assert_eq!(std::fs::read(&marker).unwrap(), b"prior directory contents");
    assert_eq!(std::fs::read(&stale_file).unwrap(), b"prior file contents");
}

#[test]
fn project_session_rejects_oversize_without_lf_or_eof_and_finishes_authority() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest();
    for profile in [
        None,
        Some("--allow-project-rename"),
        Some("--allow-project-workflow"),
    ] {
        let before = fixture.inventory();
        let mut arguments = vec!["semapraxd", "--stdio", "--manifest-path", manifest.as_str()];
        arguments.extend(["--max-request-bytes", "64"]);
        arguments.extend(profile);
        let mut pipe = OpenPipe::new();
        let mut output = Vec::new();
        // `Ok` means the loop ended and `finish_authority` accepted the
        // bound Project after the rejection.
        session::serve(&mut pipe, &mut output, parse(&arguments)).unwrap();
        assert_single_rejection(&output, "request exceeds configured byte limit", &pipe);
        assert_eq!(
            fixture.inventory(),
            before,
            "{profile:?} changed the Project"
        );
    }
}

#[test]
fn selected_law_profiles_reject_oversize_without_lf_or_eof() {
    // Both configured paths stay absent under an exclusively acquired root.
    let root = FixtureRoot::new();
    let missing = root.path.join("missing");
    let law_executable = missing.join("z3");
    let manifest_path = missing.join("semaprax.toml");
    let arguments = [
        "semapraxd",
        "--stdio",
        "--allow-project-law-workflow",
        "--law-tool",
        "z3",
        "--law-executable",
        law_executable.to_str().unwrap(),
        "--law-version-line",
        "Z3 version 0.0.0",
        "--manifest-path",
        manifest_path.to_str().unwrap(),
        "--max-request-bytes",
        "64",
    ];
    let config = parse(&arguments);
    let mut pipe = OpenPipe::new();
    let mut output = Vec::new();
    selected_law::serve_authenticated(
        &mut pipe,
        &mut output,
        &config,
        config.manifest_path(),
        config.law_tool().unwrap(),
    )
    .unwrap();
    assert_single_rejection(&output, "request exceeds configured byte limit", &pipe);

    let mut mcp_arguments = arguments.to_vec();
    mcp_arguments.push("--mcp");
    let config = parse(&mcp_arguments);
    let mut pipe = OpenPipe::new();
    let mut output = Vec::new();
    selected_law_mcp::serve_authenticated(&mut pipe, &mut output, &config).unwrap();
    assert_single_rejection(&output, "MCP request exceeds configured byte limit", &pipe);
    assert!(std::fs::read_dir(&root.path).unwrap().next().is_none());
}
