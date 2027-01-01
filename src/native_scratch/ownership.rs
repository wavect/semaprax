//! Authenticated inventory of the scratch one supervised invocation created.
//!
//! The supervisor owns a private root with one ledger file and gives the worker
//! a fresh key. Both copies of `native_scratch` in that worker append to the
//! ledger. Entries are evidence for the supervisor's own later checks: every
//! recorded identity and digest is observed again before anything is removed.
//!
//! The compiler, the program and their descendants are trusted to stay in the
//! supervised process group. Nothing here detects or contains one that leaves.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use same_file::Handle;
use sha2::{Digest as _, Sha256};

use super::{changed, one_component, plain, Scratch, INVENTORY_KEY};

const LEDGER: &str = "inventory";
const DOMAIN: &[u8] = b"semaprax.scratch-inventory.v1\0";
/// Artifact rows after the supervisor row.
const MAX_RECORDS: usize = 8;
const MAX_LEDGER: u64 = 4096;
const MAX_ARTIFACT: u64 = 32 * 1024 * 1024;
/// The deadline is checked before each read of this size.
const CHUNK: usize = 16 * 1024;

type Key = [u8; 32];

/// The worker's append-only side.
pub struct Recorder {
    ledger: PathBuf,
    key: Key,
}

impl Recorder {
    /// Absent outside a supervised worker. Scratch works without accounting,
    /// and the supervisor then retains what it cannot attribute.
    pub fn from_environment() -> Option<Self> {
        let key = std::env::var(INVENTORY_KEY).ok()?;
        Self::open(
            std::env::temp_dir().join(LEDGER),
            key.as_bytes(),
            std::os::unix::process::parent_id(),
        )
    }

    /// A key in the environment is not enough. The ledger must already hold a
    /// row under that key which names this process's parent as the supervisor,
    /// so an ordinary invocation ignores an ambient or inherited key.
    fn open(ledger: PathBuf, key: &[u8], parent: u32) -> Option<Self> {
        let key = decode(key)?;
        plain(&ledger, false).ok()?;
        let bytes = contents(&File::open(&ledger).ok()?).ok()?;
        let supervisor = parse(&key, &bytes).ok()?.supervisor;
        (supervisor == parent).then_some(Self { ledger, key })
    }

    pub fn directory(&self, scratch: &Scratch) -> io::Result<()> {
        let identity = node(scratch.directory_identity.as_file())?;
        self.append("directory", &scratch.directory, "-", &identity)
    }

    pub fn file(&self, scratch: &Scratch) -> io::Result<()> {
        let handle = scratch
            .file_identity
            .as_ref()
            .ok_or_else(|| changed("no retained file to record"))?;
        let leaf = component(&scratch.file)?;
        // This runs inside the worker, where the supervisor's group kill is
        // the time bound. An interrupted digest leaves the file unrecorded.
        let identity = fingerprint(handle.as_file(), || Ok(()))?;
        self.append("file", &scratch.directory, leaf, &identity)
    }

    fn append(&self, kind: &str, directory: &Path, leaf: &str, identity: &str) -> io::Result<()> {
        let name = component(directory)?;
        plain(&self.ledger, false)?;
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&self.ledger)?;
        let prior = contents(&file)?;
        // Never extend a ledger that this key did not authenticate.
        parse(&self.key, &prior)?;
        let row = seal_row(
            &self.key,
            &prior,
            &std::format!("{kind} {name} {leaf} {identity}"),
        );
        let rows = prior.iter().filter(|&&byte| byte == b'\n').count();
        if rows > MAX_RECORDS || (prior.len() + row.len()) as u64 > MAX_LEDGER {
            return Err(changed("scratch inventory is full"));
        }
        file.write_all(row.as_bytes())
    }
}

/// The supervisor's side: a retained private root, its ledger and the key.
#[allow(dead_code)] // Only the CLI copy supervises a worker.
pub struct Inventory {
    root: Scratch,
    key: Key,
}

#[allow(dead_code)] // Only the CLI copy supervises a worker.
impl Inventory {
    pub fn create() -> io::Result<Self> {
        let key = fresh_key()?;
        let root = Scratch::create_unrecorded(LEDGER, Some(supervisor_row(&key).as_bytes()))?;
        Ok(Self { root, key })
    }

    /// Hand the worker its private root and the key for this invocation.
    pub fn attach(&self, command: &mut Command) {
        command
            .env("TMPDIR", &self.root.directory)
            .env(INVENTORY_KEY, hex(&self.key));
    }

    /// Call once the worker has settled. Pass the end of the remaining cleanup
    /// allowance in `reclaim` only if its process group is also gone. Without
    /// it, recorded artifacts stay in place. Whatever is not proven before
    /// that instant stays too. An error means that something was retained.
    pub fn settle(mut self, reclaim: Option<Instant>) -> io::Result<()> {
        self.root.bind_directory()?;
        self.root.verify_file()?;
        let ledger = self
            .root
            .file_identity
            .as_ref()
            .ok_or_else(|| changed("scratch inventory is not retained"))?;
        let owned = parse(&self.key, &contents(ledger.as_file())?)?.owned;
        if let Some(end) = reclaim {
            for artifact in owned {
                before(end)?;
                // A refused artifact stays and fails the final inventory below.
                let _ = artifact.reclaim(&self.root, end);
            }
            before(end)?;
        }
        self.root.seal()?;
        self.root.cleanup()
    }
}

/// One recorded scratch directory and, once recorded, its only file.
#[allow(dead_code)] // The worker parses only to validate its prefix.
struct Owned {
    name: String,
    identity: String,
    file: Option<(String, String)>,
}

#[allow(dead_code)] // Only the CLI copy supervises a worker.
impl Owned {
    fn reclaim(self, root: &Scratch, end: Instant) -> io::Result<()> {
        root.bind_directory()?;
        let directory = root.directory.join(&self.name);
        match fs::symlink_metadata(&directory) {
            // The worker already completed its own cleanup.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
            Ok(_) => plain(&directory, true)?,
        }
        let directory_identity = Handle::from_path(&directory)?;
        if node(directory_identity.as_file())? != self.identity {
            return Err(changed("recorded scratch directory changed"));
        }
        let (leaf, expected) = self.file.unzip();
        let mut scratch = Scratch {
            parent: root.directory.clone(),
            parent_identity: Handle::from_path(&root.directory)?,
            file: directory.join(leaf.as_deref().unwrap_or("unrecorded")),
            directory,
            directory_identity,
            file_identity: None,
            sealed: false,
            recorder: None,
        };
        if scratch.inventory(false).is_ok() {
            before(end)?;
            return scratch.remove_empty();
        }
        let expected = expected.ok_or_else(|| changed("scratch file was not recorded"))?;
        scratch.inventory(true)?;
        plain(&scratch.file, false)?;
        let file = Handle::from_path(&scratch.file)?;
        // Identity and length are cheap, so a mismatch there reads no content.
        let shape = std::format!("{} ", shape(file.as_file())?);
        if !expected.starts_with(&shape) || fingerprint(file.as_file(), || before(end))? != expected
        {
            return Err(changed("recorded scratch file changed"));
        }
        scratch.file_identity = Some(file);
        scratch.seal()?;
        before(end)?;
        scratch.cleanup()
    }
}

/// An authenticated ledger: its supervisor's process ID, then the artifacts.
struct Ledger {
    supervisor: u32,
    #[allow(dead_code)] // The worker parses only to validate its prefix.
    owned: Vec<Owned>,
}

/// Accept the whole ledger or none of it. Each tag also covers every earlier
/// row, so rows cannot be reordered, replaced or taken from another owner.
fn parse(key: &Key, bytes: &[u8]) -> io::Result<Ledger> {
    let invalid = || changed("scratch inventory is not authentic");
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let mut supervisor = None;
    let mut owned: Vec<Owned> = Vec::new();
    let mut offset = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let row = line.strip_suffix('\n').ok_or_else(invalid)?;
        let (body, tag) = row.rsplit_once(' ').ok_or_else(invalid)?;
        if index > MAX_RECORDS
            || tag != authenticate(key, &[DOMAIN, &bytes[..offset], body.as_bytes()])
        {
            return Err(invalid());
        }
        offset += line.len();
        let mut fields = body.splitn(4, ' ');
        let (Some(kind), Some(name), Some(leaf), Some(identity)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(invalid());
        };
        if !one_component(Path::new(name)) || !one_component(Path::new(leaf)) {
            return Err(invalid());
        }
        if (index == 0) != (kind == "supervisor") {
            return Err(invalid());
        }
        match kind {
            "supervisor" => supervisor = Some(identity.parse::<u32>().map_err(|_| invalid())?),
            "directory" => owned.push(Owned {
                name: name.to_owned(),
                identity: identity.to_owned(),
                file: None,
            }),
            "file" => {
                let owner = owned
                    .iter_mut()
                    .rev()
                    .find(|owner| owner.name == name && owner.file.is_none())
                    .ok_or_else(invalid)?;
                owner.file = Some((leaf.to_owned(), identity.to_owned()));
            }
            _ => return Err(invalid()),
        }
    }
    Ok(Ledger {
        supervisor: supervisor.ok_or_else(invalid)?,
        owned,
    })
}

fn seal_row(key: &Key, prior: &[u8], body: &str) -> String {
    let tag = authenticate(key, &[DOMAIN, prior, body.as_bytes()]);
    std::format!("{body} {tag}\n")
}

/// The first row binds the key to the process that will start the worker.
#[allow(dead_code)] // Only the CLI copy supervises a worker.
fn supervisor_row(key: &Key) -> String {
    let body = std::format!("supervisor - - {}", std::process::id());
    seal_row(key, b"", &body)
}

#[allow(dead_code)] // Only the CLI copy supervises a worker.
fn before(end: Instant) -> io::Result<()> {
    if Instant::now() < end {
        Ok(())
    } else {
        Err(io::ErrorKind::TimedOut.into())
    }
}

fn component(path: &Path) -> io::Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.contains(char::is_whitespace))
        .ok_or_else(|| changed("scratch name cannot be recorded"))
}

fn contents(mut file: &File) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    file.take(MAX_LEDGER + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_LEDGER {
        return Err(changed("scratch inventory exceeds its bound"));
    }
    Ok(bytes)
}

fn node(file: &File) -> io::Result<String> {
    let metadata = file.metadata()?;
    Ok(std::format!("{} {}", metadata.dev(), metadata.ino()))
}

/// Device, inode and length. An oversized file is refused before any read.
fn shape(file: &File) -> io::Result<String> {
    let length = file.metadata()?.len();
    if length > MAX_ARTIFACT {
        return Err(changed("scratch artifact exceeds the accounting bound"));
    }
    Ok(std::format!("{} {length}", node(file)?))
}

/// The shape and a content digest, so a rewritten file also differs. `check`
/// runs before every chunk and its first error ends the digest.
fn fingerprint(mut file: &File, mut check: impl FnMut() -> io::Result<()>) -> io::Result<String> {
    let shape = shape(file)?;
    let expected = file.metadata()?.len();
    file.seek(SeekFrom::Start(0))?;
    let mut digest = Sha256::new();
    let mut length = 0u64;
    let mut chunk = [0u8; CHUNK];
    loop {
        check()?;
        let count = file.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        length += count as u64;
        if length > expected {
            break;
        }
        digest.update(&chunk[..count]);
    }
    if length != expected || self::shape(file)? != shape {
        return Err(changed("scratch artifact changed while it was read"));
    }
    Ok(std::format!("{shape} {}", hex(&digest.finalize())))
}

/// HMAC-SHA256. The private toolchain compiles this file with `sha2` only.
fn authenticate(key: &Key, parts: &[&[u8]]) -> String {
    let mut pads = [[0x36u8; 64], [0x5cu8; 64]];
    for pad in &mut pads {
        for (byte, secret) in pad.iter_mut().zip(key) {
            *byte ^= *secret;
        }
    }
    let mut inner = Sha256::new();
    inner.update(pads[0]);
    for part in parts {
        inner.update(part);
    }
    let mut outer = Sha256::new();
    outer.update(pads[1]);
    outer.update(inner.finalize());
    hex(&outer.finalize())
}

#[allow(dead_code)] // Only the CLI copy supervises a worker.
fn fresh_key() -> io::Result<Key> {
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|_| changed("no entropy for the scratch inventory"))?;
    Ok(key)
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| std::format!("{byte:02x}"))
        .collect()
}

fn decode(text: &[u8]) -> Option<Key> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let mut key = [0; 32];
    if text.len() != 2 * key.len() {
        return None;
    }
    for (byte, pair) in key.iter_mut().zip(text.chunks_exact(2)) {
        *byte = (digit(pair[0])? << 4) | digit(pair[1])?;
    }
    Some(key)
}

#[cfg(test)]
#[path = "ownership/tests.rs"]
mod tests;
