//! Explicitly granted package commands (`docs/PACKAGE-COMMANDS-V1.md`).
//! One command is one directory below a private destination. It holds the
//! executable and its receipt, so one directory rename installs or upgrades it.
use super::super::super::{native_scratch::Scratch, source_execution};
use super::source_catalog::{coordinate, digest, is_pin, Pinned};
use super::source_install::errors;
use super::source_stage::{
    private_destination, read_executable, read_input, remove_entries, write_new, Stage,
};
use semaprax::package_lock_v3::{self as lock, LockOptions};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const SCHEMA: &str = "semaprax.package-command.v1";
const RECEIPT: &str = "receipt.json";
const TARGET: &str = "native64";
const MAX_RECEIPT_BYTES: usize = 64 * 1024;
const MAX_EXECUTABLE_BYTES: usize = 64 * 1024 * 1024;
const MAX_CAPABILITIES: usize = 16;
const USAGE: &str = "expected command install|upgrade DEST PACKAGE@X.Y.Z NAME, or command inspect|remove DEST NAME, with their options";

/// A publisher's declaration. The catalog pin covers it, and [`Self::check`]
/// replays every claim against the verified source.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
    pub(super) command: String,
    pub(super) package: String,
    pub(super) version: String,
    entry: String,
    targets: Vec<String>,
    capabilities: Vec<String>,
    #[serde(default)]
    pub(super) revoked: bool,
}

fn name_ok(name: &str) -> bool {
    name.len() <= 64
        && !name.ends_with('-')
        && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn text_ok(text: &str) -> bool {
    (1..=256).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}

impl Declaration {
    pub(super) fn key(&self) -> (&str, &str, &str) {
        (&self.package, &self.version, &self.command)
    }

    pub(super) fn well_formed(&self) -> bool {
        name_ok(&self.command)
            && coordinate(&format!("{}@{}", self.package, self.version)).is_ok()
            && text_ok(&self.entry)
            && self.targets == [TARGET]
            && self.capabilities.len() <= MAX_CAPABILITIES
            && self.capabilities.iter().all(|c| text_ok(c))
            && self.capabilities.windows(2).all(|p| p[0] < p[1])
    }

    /// Bind the declaration to the source of its package and return that
    /// program. Nothing in the declaration is trusted on its own.
    pub(super) fn check(&self, subject: &str) -> Result<semaprax::ast::Program, String> {
        let verified = lock::verify_dependency_subject(subject).map_err(|e| errors(vec![e]))?;
        if verified.coordinate.package != self.package
            || verified.coordinate.version != self.version
        {
            return Err("command declaration names a different package".into());
        }
        if !verified.dependencies.is_empty() {
            return Err("a command package cannot have package dependencies".into());
        }
        let program = semaprax::parse(&verified.canonical_source, Path::new("package-command.spx"))
            .map_err(|e| errors(vec![e]))?;
        if !program.functions.iter().any(|f| {
            f.name == "main"
                && f.explicit_id
                && f.stable_id == self.entry
                && f.type_parameters.is_empty()
        }) {
            return Err("command entry is not the explicit identity of the package's main".into());
        }
        let declared: BTreeSet<&String> = self.capabilities.iter().collect();
        let permits: BTreeSet<&String> = program.permits.iter().collect();
        if declared != permits || !verified.capabilities.iter().all(|c| declared.contains(c)) {
            return Err("declared command capabilities differ from the package permits".into());
        }
        if !program.permits.is_empty()
            && !semaprax::source_command::runs_as_command(&program.permits)
            && !semaprax::source_grants::selects(&program.permits)
        {
            return Err("package permits are outside the native command profile".into());
        }
        Ok(program)
    }
}

/// What the operator names on the command line. It must equal the declaration:
/// a missing capability is not implied and a surplus one is not ignored.
struct Grant {
    entry: String,
    target: String,
    capabilities: BTreeSet<String>,
}

impl Grant {
    fn parse(options: &[String]) -> Result<Self, String> {
        let [e, entry, t, target, rest @ ..] = options else {
            return Err("expected --entry ID --target native64 before the catalog options".into());
        };
        if e != "--entry" || t != "--target" || rest.len() % 2 != 0 {
            return Err(
                "expected --entry ID --target native64 [--allow-capability NAME]...".into(),
            );
        }
        let mut capabilities = BTreeSet::new();
        for pair in rest.chunks_exact(2) {
            if pair[0] != "--allow-capability" || !capabilities.insert(pair[1].clone()) {
                return Err("expected each --allow-capability NAME once".into());
            }
        }
        Ok(Self {
            entry: entry.clone(),
            target: target.clone(),
            capabilities,
        })
    }

    fn approve(&self, declared: &Declaration) -> Result<(), String> {
        if self.entry != declared.entry {
            return Err("selected entry is not the declared command entry".into());
        }
        if !declared.targets.contains(&self.target) {
            return Err("selected target is not declared by the command".into());
        }
        let wanted: BTreeSet<_> = declared.capabilities.iter().cloned().collect();
        if let Some(missing) = wanted.difference(&self.capabilities).next() {
            return Err(format!(
                "command requires --allow-capability {missing}, which was not granted"
            ));
        }
        if let Some(surplus) = self.capabilities.difference(&wanted).next() {
            return Err(format!("command does not declare capability {surplus}"));
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema: String,
    command: String,
    package: String,
    version: String,
    subject: String,
    entry: String,
    target: String,
    host: String,
    capabilities: Vec<String>,
    compiler: String,
    pin: String,
    at: u64,
    sha256: String,
    bytes: usize,
}

impl Receipt {
    fn well_formed(&self) -> bool {
        self.schema == SCHEMA
            && name_ok(&self.command)
            && coordinate(&format!("{}@{}", self.package, self.version)).is_ok()
            && text_ok(&self.entry)
            && self.target == TARGET
            && text_ok(&self.host)
            && coordinate(&format!("vendor.compiler@{}", self.compiler)).is_ok()
            && is_pin(&self.subject)
            && is_pin(&self.pin)
            && is_pin(&self.sha256)
            && (1..=MAX_EXECUTABLE_BYTES).contains(&self.bytes)
            && self.capabilities.len() <= MAX_CAPABILITIES
            && self.capabilities.iter().all(|cap| text_ok(cap))
            && self.capabilities.windows(2).all(|pair| pair[0] < pair[1])
    }
}

struct Installed {
    receipt: Receipt,
    digest: String,
    directory: PathBuf,
}

impl Installed {
    fn load(destination: &Path, name: &str, expected: Option<&str>) -> Result<Self, String> {
        let directory = destination.join(name);
        let raw = read_input(&directory, RECEIPT, MAX_RECEIPT_BYTES)
            .map_err(|e| format!("command has no readable receipt: {e}"))?;
        let digest = digest(&raw);
        if expected.is_some_and(|pin| pin != digest) {
            return Err("command receipt differs from the expected digest".into());
        }
        let receipt: Receipt =
            serde_json::from_slice(&raw).map_err(|_| "invalid command receipt")?;
        if !receipt.well_formed()
            || receipt.command != name
            || serde_json::to_vec(&receipt).map_err(|_| "invalid command receipt")? != raw
        {
            return Err("invalid command receipt".into());
        }
        Ok(Self {
            receipt,
            digest,
            directory,
        })
    }

    fn verify_executable(&self) -> Result<(), String> {
        let bytes = read_executable(&self.directory, &self.receipt.command, MAX_EXECUTABLE_BYTES)?;
        if bytes.len() != self.receipt.bytes || digest(&bytes) != self.receipt.sha256 {
            return Err("installed executable differs from its receipt".into());
        }
        Ok(())
    }

    /// An upgrade replaces the directory, so nothing else may live in it.
    fn refuse_unrelated(&self) -> Result<(), String> {
        for entry in std::fs::read_dir(&self.directory).map_err(|e| e.to_string())? {
            let name = entry.map_err(|e| e.to_string())?.file_name();
            if name != RECEIPT && name != self.receipt.command.as_str() {
                return Err("command directory holds unrelated files. Move them first".into());
            }
        }
        Ok(())
    }

    fn recheck(&self, destination: &Path, name: &str) -> Result<(), String> {
        let current = Self::load(destination, name, Some(&self.digest))?;
        current.verify_executable()?;
        current.refuse_unrelated()
    }

    fn report(&self, status: &str) -> Result<Value, String> {
        let mut value = serde_json::to_value(&self.receipt).map_err(|_| "cannot encode receipt")?;
        value["status"] = json!(status);
        value["receipt"] = json!(self.digest);
        let executable = self.directory.join(&self.receipt.command);
        value["executable"] = json!(executable.to_string_lossy());
        Ok(value)
    }
}

fn destination(value: &str) -> Result<PathBuf, String> {
    if value.is_empty() || value.starts_with('-') {
        return Err("select an existing private destination directory".into());
    }
    std::path::absolute(value).map_err(|_| "invalid destination directory".into())
}

/// The catalog options begin at the option that names the catalog.
fn split_catalog(options: &[String]) -> (&[String], &[String]) {
    let at = options
        .iter()
        .position(|o| o == "--directory" || o == "--registry")
        .unwrap_or(options.len());
    options.split_at(at)
}

fn expected_receipt(options: &[String]) -> Result<(Option<&str>, &[String]), String> {
    match options {
        [flag, pin, rest @ ..] if flag == "--receipt" => {
            if !is_pin(pin) {
                return Err("expected --receipt sha256:HEX".into());
            }
            Ok((Some(pin), rest))
        }
        _ => Ok((None, options)),
    }
}

fn numbers(version: &str) -> Result<Vec<u32>, String> {
    version
        .split('.')
        .map(|n| n.parse().map_err(|_| "invalid installed version".into()))
        .collect()
}

/// Build with the ordinary native route. The package supplies no build step.
fn build(program: &semaprax::ast::Program) -> Result<Vec<u8>, String> {
    if !cfg!(target_pointer_width = "64") {
        return Err("native64 commands require a 64-bit host".into());
    }
    let source = source_execution::native_source(program).map_err(|e| errors(vec![e]))?;
    let leaf = "program";
    let mut scratch =
        Scratch::create(leaf, None).map_err(|e| format!("cannot create build scratch: {e}"))?;
    let built = semaprax::codegen::compile_native_executable(&source, scratch.path())
        .map_err(|e| errors(vec![e]))
        .and_then(|()| scratch.seal().map_err(|e| e.to_string()))
        .and_then(|()| {
            let parent = scratch.path().parent().ok_or("invalid build scratch")?;
            read_input(parent, leaf, MAX_EXECUTABLE_BYTES)
        });
    let _ = scratch.discard();
    built
}

fn place(
    destination: &Path,
    selected: &str,
    name: &str,
    options: &[String],
    upgrade: bool,
) -> Result<Value, String> {
    let (package, version) = coordinate(selected)?;
    let (options, catalog) = split_catalog(options);
    let (expected, options) = if upgrade {
        expected_receipt(options)?
    } else {
        (None, options)
    };
    let grant = Grant::parse(options)?;
    let output = destination.join(name);
    // The stage retains the identity of what it replaces before it is checked.
    let stage = if upgrade {
        Stage::replacing(&output)?
    } else {
        Stage::new(&output)?
    };
    let previous = if upgrade {
        let old = Installed::load(destination, name, expected)?;
        old.verify_executable()?;
        old.refuse_unrelated()?;
        if old.receipt.package != package {
            return Err("installed command belongs to a different package".into());
        }
        if numbers(version)? <= numbers(&old.receipt.version)? {
            return Err("upgrade requires a newer package version".into());
        }
        Some(old)
    } else {
        None
    };
    let mut catalog = Pinned::open(catalog)?;
    let declared = catalog.command(package, version, name)?;
    grant.approve(&declared)?;
    let subject = catalog.command_subject(package, version)?;
    let program = declared.check(&subject)?;
    let subject_digest = digest(subject.as_bytes());
    // Selecting a package enforces its minimum compiler. Cataloging does not.
    let limits = LockOptions::new(lock::MAX_OUTPUT_BYTES).map_err(|e| errors(vec![e]))?;
    lock::generate(&[subject], &limits).map_err(errors)?;
    let executable = build(&program)?;
    let receipt = Receipt {
        schema: SCHEMA.into(),
        command: name.into(),
        package: package.into(),
        version: version.into(),
        subject: subject_digest,
        entry: declared.entry,
        target: grant.target,
        host: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
        capabilities: declared.capabilities,
        compiler: env!("CARGO_PKG_VERSION").into(),
        pin: catalog.pin,
        at: catalog.at,
        sha256: digest(&executable),
        bytes: executable.len(),
    };
    let wire = serde_json::to_vec(&receipt).map_err(|_| "cannot encode command receipt")?;
    write_new(&stage.path().join(name), &executable, 0o700)?;
    if read_executable(stage.path(), name, MAX_EXECUTABLE_BYTES)? != executable {
        return Err("staged executable changed".into());
    }
    write_new(&stage.path().join(RECEIPT), &wire, 0o600)?;
    let installed = Installed {
        receipt,
        digest: digest(&wire),
        directory: output,
    };
    if !upgrade {
        stage.publish()?;
        return installed.report("installed");
    }
    // A build can take a long time. Do not displace or delete an old command
    // whose receipt, executable or directory contents changed in the meantime.
    if let Some(old) = &previous {
        old.recheck(destination, name)?;
    }
    let displaced = stage.exchange()?;
    let mut report = installed.report("upgraded")?;
    // The new version is live. Failing to delete the old one cannot undo that.
    if !remove_entries(&displaced, &[name, RECEIPT]).unwrap_or(false) {
        report["displaced"] = json!(displaced.to_string_lossy());
    }
    Ok(report)
}

fn inspect(destination: &Path, name: &str, options: &[String]) -> Result<Value, String> {
    let (options, catalog) = split_catalog(options);
    let (expected, []) = expected_receipt(options)? else {
        return Err("expected [--receipt sha256:HEX] and optional catalog options".into());
    };
    let installed = Installed::load(destination, name, expected)?;
    installed.verify_executable()?;
    let revocation = if catalog.is_empty() {
        "unchecked"
    } else {
        let receipt = &installed.receipt;
        Pinned::open(catalog)?.revocation(
            &receipt.package,
            &receipt.version,
            name,
            &receipt.subject,
        )?
    };
    let mut report = installed.report("verified")?;
    report["revocation"] = json!(revocation);
    Ok(report)
}

fn remove(destination: &Path, name: &str, options: &[String]) -> Result<Value, String> {
    let (expected, []) = expected_receipt(options)? else {
        return Err("expected only [--receipt sha256:HEX]".into());
    };
    let installed = Installed::load(destination, name, expected)?;
    // An interrupted removal deletes the executable first. Finish it.
    let executable = installed.directory.join(name);
    let absent = std::fs::symlink_metadata(&executable)
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if !absent {
        installed.verify_executable()?;
    }
    let emptied = remove_entries(&installed.directory, &[name, RECEIPT])?;
    let mut report = installed.report("removed")?;
    report["unrelated_files_kept"] = json!(!emptied);
    Ok(report)
}

pub(super) fn run(args: &[String]) -> Result<Value, String> {
    let (verb, root, selected, name, options) = match args {
        [verb, root, selected, name, options @ ..]
            if matches!(verb.as_str(), "install" | "upgrade") =>
        {
            (verb, root, Some(selected), name, options)
        }
        [verb, root, name, options @ ..] if matches!(verb.as_str(), "inspect" | "remove") => {
            (verb, root, None, name, options)
        }
        _ => return Err(USAGE.into()),
    };
    if !name_ok(name) {
        return Err("invalid command name".into());
    }
    let root = destination(root)?;
    private_destination(&root)?;
    match selected {
        Some(selected) => place(&root, selected, name, options, verb == "upgrade"),
        None if verb == "inspect" => inspect(&root, name, options),
        None => remove(&root, name, options),
    }
}

#[cfg(all(test, any(target_os = "linux", target_vendor = "apple")))]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    #[test]
    fn upgrade_rechecks_original_receipt_executable_and_directory() {
        let root =
            std::env::temp_dir().join(format!("semaprax-command-recheck-{}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let directory = root.join("tool");
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
        let executable = b"original executable";
        let receipt = Receipt {
            schema: SCHEMA.into(),
            command: "tool".into(),
            package: "vendor.tool".into(),
            version: "1.0.0".into(),
            subject: digest(b"subject"),
            entry: "vendor.main".into(),
            target: TARGET.into(),
            host: "host".into(),
            capabilities: vec![],
            compiler: "0.15.0".into(),
            pin: digest(b"pin"),
            at: 1,
            sha256: digest(executable),
            bytes: executable.len(),
        };
        assert!(receipt.well_formed());
        let mut bad = receipt.clone();
        bad.package = "../outside".into();
        assert!(!bad.well_formed());
        bad = receipt.clone();
        bad.version = "01.0.0".into();
        assert!(!bad.well_formed());
        bad = receipt.clone();
        bad.target = "wasm32".into();
        assert!(!bad.well_formed());
        bad = receipt.clone();
        bad.pin = "sha256:bad".into();
        assert!(!bad.well_formed());
        bad = receipt.clone();
        bad.capabilities = vec!["b".into(), "a".into()];
        assert!(!bad.well_formed());
        bad.capabilities = vec!["a".into(), "a".into()];
        assert!(!bad.well_formed());
        let wire = serde_json::to_vec(&receipt).unwrap();
        write_new(&directory.join("tool"), executable, 0o700).unwrap();
        std::fs::write(directory.join(RECEIPT), &wire).unwrap();
        let original = Installed::load(&root, "tool", None).unwrap();
        assert!(original.recheck(&root, "tool").is_ok());
        std::fs::set_permissions(
            directory.join("tool"),
            std::fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        assert!(original.verify_executable().is_err());
        std::fs::set_permissions(
            directory.join("tool"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(private_destination(&root).is_err());
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();

        std::fs::write(directory.join("tool"), b"replacement").unwrap();
        assert!(original.recheck(&root, "tool").is_err());
        std::fs::write(directory.join("tool"), executable).unwrap();
        std::fs::write(directory.join(RECEIPT), b"{}").unwrap();
        assert!(original.recheck(&root, "tool").is_err());
        std::fs::write(directory.join(RECEIPT), &wire).unwrap();
        std::fs::write(directory.join("unrelated"), b"keep").unwrap();
        assert!(original.recheck(&root, "tool").is_err());
        assert_eq!(std::fs::read(directory.join("unrelated")).unwrap(), b"keep");
        std::fs::remove_dir_all(root).unwrap();
    }
}
