use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(std::format!(
            "semaprax-ownership-test-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            hex(&fresh_key().unwrap()[..8])
        ));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }

    fn supervisor(&self, name: &str) -> Inventory {
        let key = fresh_key().unwrap();
        let row = supervisor_row(&key);
        let root = Scratch::create_in(&self.0, LEDGER, Some(row.as_bytes()), || name.into());
        Inventory {
            root: root.unwrap(),
            key,
        }
    }
}

/// An allowance that no test exhausts.
fn soon() -> Option<Instant> {
    Some(Instant::now() + std::time::Duration::from_secs(60))
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Create scratch the way a supervised worker does, without its environment.
fn worker(owner: &Inventory, name: &str, leaf: &str, contents: Option<&[u8]>) -> Scratch {
    let mut scratch = Scratch::allocate(&owner.root.directory, leaf, || name.into()).unwrap();
    scratch.account(Some(Recorder {
        ledger: owner.root.file.clone(),
        key: owner.key,
    }));
    assert!(scratch.recorder.is_some());
    scratch.populate(contents).unwrap();
    scratch
}

fn executable(owner: &Inventory, name: &str) -> Scratch {
    let mut scratch = worker(owner, name, "program", None);
    fs::write(scratch.path(), b"linked").unwrap();
    scratch.seal().unwrap();
    scratch
}

#[test]
fn interrupted_compilation_and_execution_are_reclaimed() {
    let fixture = Fixture::new();
    let compiling = fixture.supervisor("compiling");
    drop(worker(&compiling, "output", "program", None));
    drop(worker(&compiling, "source", "source.c", Some(b"int x;")));
    compiling.settle(soon()).unwrap();

    let running = fixture.supervisor("running");
    let mut program = worker(&running, "output", "program", None);
    let mut source = worker(&running, "source", "source.c", Some(b"int x;"));
    source.seal().unwrap();
    source.cleanup().unwrap();
    fs::write(program.path(), b"linked").unwrap();
    program.seal().unwrap();
    drop(program);
    running.settle(soon()).unwrap();
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
}

#[test]
fn without_cancellation_recorded_scratch_is_retained() {
    let fixture = Fixture::new();
    let owner = fixture.supervisor("owner");
    let source = worker(&owner, "source", "source.c", Some(b"int x;"));
    assert!(owner.settle(None).is_err());
    assert_eq!(fs::read(source.path()).unwrap(), b"int x;");
    fixture.supervisor("unused").settle(None).unwrap();
}

#[test]
fn an_unsealed_output_is_retained() {
    let fixture = Fixture::new();
    let owner = fixture.supervisor("owner");
    let output = worker(&owner, "output", "program", None);
    fs::write(output.path(), b"partial").unwrap();
    assert!(owner.settle(soon()).is_err());
    assert_eq!(fs::read(output.path()).unwrap(), b"partial");
}

#[test]
fn stale_identities_and_changed_contents_are_preserved() {
    let fixture = Fixture::new();
    let owner = fixture.supervisor("owner");
    let replaced = executable(&owner, "replaced");
    fs::rename(replaced.path(), fixture.0.join("displaced")).unwrap();
    fs::write(replaced.path(), b"linked").unwrap();
    let rewritten = executable(&owner, "rewritten");
    fs::write(rewritten.path(), b"edited").unwrap();
    let moved = worker(&owner, "moved", "program", None);
    fs::rename(&moved.directory, fixture.0.join("elsewhere")).unwrap();
    fs::create_dir(&moved.directory).unwrap();
    assert!(owner.settle(soon()).is_err());
    assert_eq!(fs::read(replaced.path()).unwrap(), b"linked");
    assert_eq!(fs::read(fixture.0.join("displaced")).unwrap(), b"linked");
    assert_eq!(fs::read(rewritten.path()).unwrap(), b"edited");
    assert!(moved.directory.is_dir());
}

#[test]
fn an_extra_file_keeps_its_directory_but_not_its_neighbour() {
    let fixture = Fixture::new();
    let owner = fixture.supervisor("owner");
    let program = executable(&owner, "output");
    let source = worker(&owner, "source", "source.c", Some(b"int x;"));
    let extra = source.directory.join("extra");
    fs::write(&extra, b"foreign").unwrap();
    assert!(owner.settle(soon()).is_err());
    assert!(!program.directory.exists());
    assert_eq!(fs::read(&extra).unwrap(), b"foreign");
    assert_eq!(fs::read(source.path()).unwrap(), b"int x;");
}

#[test]
fn an_altered_ledger_removes_nothing() {
    let fixture = Fixture::new();
    let cases: [(&str, fn(&mut Vec<u8>)); 4] = [
        ("torn", |bytes| {
            bytes.pop();
        }),
        ("edited", |bytes| bytes[0] ^= 1),
        ("appended", |bytes| {
            bytes.extend_from_slice(b"directory a - 1 1 0\n");
        }),
        ("headless", |bytes| {
            let end = bytes.iter().position(|&byte| byte == b'\n').unwrap();
            bytes.drain(..=end);
        }),
    ];
    for (name, alter) in cases {
        let owner = fixture.supervisor(name);
        let program = executable(&owner, "output");
        let mut ledger = fs::read(&owner.root.file).unwrap();
        alter(&mut ledger);
        fs::write(&owner.root.file, &ledger).unwrap();
        let path = owner.root.file.clone();
        assert!(owner.settle(soon()).is_err(), "{name}");
        assert_eq!(fs::read(program.path()).unwrap(), b"linked", "{name}");
        assert_eq!(fs::read(path).unwrap(), ledger, "{name}");
    }
}

#[test]
fn parallel_owners_cannot_claim_each_other() {
    let fixture = Fixture::new();
    let (first, second) = (fixture.supervisor("first"), fixture.supervisor("second"));
    let mine = executable(&first, "output");
    let theirs = executable(&second, "output");
    // A ledger from the other invocation does not authenticate here.
    let own = fs::read(&first.root.file).unwrap();
    assert!(parse(&second.key, &own).is_err());
    first.settle(soon()).unwrap();
    assert!(!mine.directory.exists());
    assert_eq!(fs::read(theirs.path()).unwrap(), b"linked");
    second.settle(soon()).unwrap();
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
}

#[test]
fn the_ledger_is_bounded() {
    let fixture = Fixture::new();
    let owner = fixture.supervisor("owner");
    for index in 0..MAX_RECORDS {
        drop(worker(&owner, &std::format!("d{index}"), "program", None));
    }
    let mut extra =
        Scratch::allocate(&owner.root.directory, "program", || "unrecorded".into()).unwrap();
    extra.account(Some(Recorder {
        ledger: owner.root.file.clone(),
        key: owner.key,
    }));
    assert!(extra.recorder.is_none());
    assert!(owner.settle(soon()).is_err());
    assert!(extra.directory.is_dir());
}

#[test]
fn an_exhausted_allowance_removes_nothing() {
    let fixture = Fixture::new();
    let owner = fixture.supervisor("owner");
    let program = executable(&owner, "output");
    let empty = worker(&owner, "empty", "program", None);
    let ledger = owner.root.file.clone();
    assert!(owner.settle(Some(Instant::now())).is_err());
    assert_eq!(fs::read(program.path()).unwrap(), b"linked");
    assert!(empty.directory.is_dir());
    assert!(ledger.is_file());
}

#[test]
fn a_digest_stops_between_chunks_and_refuses_oversized_files_unread() {
    let fixture = Fixture::new();
    let path = fixture.0.join("artifact");
    fs::write(&path, std::vec![7u8; 5 * CHUNK]).unwrap();
    let file = File::open(&path).unwrap();
    let mut checks = 0;
    let stopped = fingerprint(&file, || {
        checks += 1;
        if checks == 3 {
            Err(io::ErrorKind::TimedOut.into())
        } else {
            Ok(())
        }
    });
    assert_eq!(stopped.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert_eq!((&file).stream_position().unwrap(), 2 * CHUNK as u64);

    // Sparse, so the bound is tested without writing that many bytes.
    let large = File::create(fixture.0.join("large")).unwrap();
    large.set_len(MAX_ARTIFACT + 1).unwrap();
    assert!(fingerprint(&large, || panic!("read an oversized artifact")).is_err());
}

#[test]
fn a_key_is_ignored_unless_the_ledger_names_the_parent() {
    let fixture = Fixture::new();
    let owner = fixture.supervisor("owner");
    let (ledger, key) = (owner.root.file.clone(), hex(&owner.key));
    let supervisor = std::process::id();
    assert!(Recorder::open(ledger.clone(), key.as_bytes(), supervisor).is_some());
    // The same key inherited by a process that the supervisor did not start.
    assert!(Recorder::open(ledger.clone(), key.as_bytes(), supervisor + 1).is_none());
    assert!(Recorder::open(ledger, &[b'0'; 64], supervisor).is_none());
    let bare = fixture.0.join("bare");
    fs::write(&bare, b"").unwrap();
    assert!(Recorder::open(bare, key.as_bytes(), supervisor).is_none());
    owner.settle(None).unwrap();
}

#[test]
fn tags_and_keys_match_their_encodings() {
    // RFC 4231 case 1. HMAC pads its 20-byte key with zeros.
    let mut key = [0; 32];
    key[..20].fill(0x0b);
    assert_eq!(
        authenticate(&key, &[b"Hi ", b"There"]),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
    assert_eq!(decode(hex(&key).as_bytes()), Some(key));
    assert_eq!(decode(b"00"), None);
    assert_eq!(decode(&[b'G'; 64]), None);
}
