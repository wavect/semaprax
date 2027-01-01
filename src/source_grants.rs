//! What the flags of one run grant a single-file command-line program
//! (`docs/TEXT-TOOLKIT-V1.md`, "Flags that grant").
//!
//! ```text
//! semaprax run report.spx --allow-write out --allow-env HOME -- q3
//! ```
//!
//! - `--allow-read <dir>`: `file_read_text` and `file_status` also take a
//!   path that begins with `<dir>/`, as the directory is written on the
//!   command. Reading below the current directory stays as it is.
//! - `--allow-write <dir>`: `file_write_new` and `file_write_atomic` take a
//!   path that begins with `<dir>/`, and no other.
//! - `--allow-env NAME`: the snapshot that `env_get_or` walks holds `NAME`
//!   when the variable is set, and no name that was not given.
//!
//! - `--allow-random BYTES`: `host_random_bytes` and `host_uuid_v4` draw at
//!   most this many bytes from the operating system (`random_ops`). Only the
//!   interpreter has it; generated C refuses the permit.
//!
//! The module still declares the permit (`fs.read`, `fs.write`,
//! `process.environment.read`, `random.read`). A flag never adds one: a flag whose permit the
//! module lacks is refused, and so is a permit to write or to read the
//! environment without its flag. Both refusals come before `main` starts and
//! have status 2.
//!
//! The directory of a flag is opened once, before `main` starts, as a shell
//! resolves it; the descriptor is the scope from then on, so a later rename
//! of the directory or of a parent changes nothing. What follows `<dir>/` in a
//! path of the program has the grammar of every path of a single file: no
//! `.`, `..` or empty part, no `\`, `:` or NUL. Each part is opened below its
//! parent without following a symbolic link.
//!
//! No flag grants `/`, `/dev` or `/proc`, or a directory in the two, whatever
//! name leads there: they hold standard input and the environment of the
//! process under other names, which the permits for those would not cover.
//! `file_write_atomic` gives the new file the permission bits of the regular
//! file it replaces, without a set-id bit; a file that did not exist has 0600.
//!
//! An executable built from such a file takes the flags before its
//! arguments, and after a flag only `--` begins the arguments, so an argument
//! that a caller passes on is never read as a flag: `prog --allow-write out
//! -- "$1"`.
//!
//! The same sentences are printed by generated C
//! (`codegen::native_source_grants`).

use crate::environment_snapshot::EnvironmentSnapshot;

pub const READ_FLAG: &str = "--allow-read";
pub const WRITE_FLAG: &str = "--allow-write";
pub const ENV_FLAG: &str = "--allow-env";
pub const RANDOM_FLAG: &str = "--allow-random";

/// The most directories the flags of one run name.
pub const MAX_DIRECTORIES: usize = 8;
/// The most variables the flags of one run name.
pub const MAX_NAMES: usize = 64;
/// The most bytes the names and values of the granted variables hold.
pub const MAX_ENVIRONMENT_BYTES: usize = crate::environment_snapshot::MAX_ENVIRONMENT_BYTES;

/// What every refusal of a flag begins with, before status 2.
pub const REFUSAL: &str = "SEMAPRAX single-file command: ";
pub const MISSING_WRITE: &str = "the module permits `fs.write`; name the directory the program \
     may write in with `--allow-write <dir>`";
pub const MISSING_ENV: &str = "the module permits `process.environment.read`; name each variable \
     the program may read with `--allow-env NAME`";
pub const MISSING_RANDOM: &str = "the module permits `random.read`; grant a budget of 1 to 65536 \
     bytes with `--allow-random BYTES`";
pub const TOO_MANY: &str = "at most 8 directories and 64 variables may be granted";
pub const TOO_LONG: &str = "the granted variables hold more than 65536 bytes";
/// After `--allow-read <dir>` or `--allow-write <dir>` behind a backquote.
pub const WITHHELD: &str = "` is `/` or in `/dev` or `/proc`, which no flag grants";
/// What a built program says when an argument follows its flags without `--`.
pub const NO_SEPARATOR: &str = "after the flags write `--` before the arguments of the program";
/// After the flag in backquotes.
pub const NO_PERMIT: [&str; 2] = [
    " is given, and the module does not permit `",
    "`; a flag never adds a permit",
];

/// The flags of one run, each list in the order of the command.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Grants {
    pub read: Vec<String>,
    pub write: Vec<String>,
    pub env: Vec<String>,
    /// The bytes of host randomness that the run may draw.
    pub random: Option<usize>,
}

impl Grants {
    pub fn is_empty(&self) -> bool {
        self.read.is_empty()
            && self.write.is_empty()
            && self.env.is_empty()
            && self.random.is_none()
    }

    /// The flags as the arguments a built program takes before its own, with
    /// the `--` that ends them. No built program has `--allow-random`.
    pub fn arguments(&self) -> Vec<String> {
        let mut arguments = Vec::new();
        for (flag, values) in [
            (READ_FLAG, &self.read),
            (WRITE_FLAG, &self.write),
            (ENV_FLAG, &self.env),
        ] {
            for value in values {
                arguments.push(flag.to_owned());
                arguments.push(value.clone());
            }
        }
        if !arguments.is_empty() {
            arguments.push("--".to_owned());
        }
        arguments
    }
}

fn permits(permits: &[String], effect: &str) -> bool {
    permits.iter().any(|permit| permit == effect)
}

/// Whether `effect` is one a single file has only with a flag.
pub fn needs_flag(effect: &str) -> bool {
    effect == crate::filesystem_ops::WRITE_EFFECT
        || effect == crate::environment_ops::EFFECT
        || effect == crate::random_ops::EFFECT
}

/// Whether the permits of a single file are those of a command-line program
/// together with writing files, reading the environment or host randomness.
pub fn selects(permits: &[String]) -> bool {
    permits.iter().any(|effect| needs_flag(effect))
        && permits
            .iter()
            .all(|effect| needs_flag(effect) || crate::source_command::admits_single_file(effect))
}

/// The directory of a flag as the text a path begins with: without the `/`
/// at its end. `/` itself is the empty text.
pub fn directory_text(written: &str) -> &str {
    written.trim_end_matches('/')
}

/// What follows `directory/` in `path`, where the path begins with it.
pub fn below<'p>(directory: &[u8], path: &'p [u8]) -> Option<&'p [u8]> {
    path.strip_prefix(directory)?.strip_prefix(b"/")
}

fn refused(reason: impl AsRef<str>) -> String {
    format!("{REFUSAL}{}", reason.as_ref())
}

/// Why this run does not start: a flag whose permit the module lacks, a
/// permit that needs a flag which is absent, or a flag that names nothing.
pub fn refusal(module: &[String], grants: &Grants) -> Option<String> {
    for (flag, values, effect) in [
        (READ_FLAG, &grants.read, crate::filesystem_ops::READ_EFFECT),
        (
            WRITE_FLAG,
            &grants.write,
            crate::filesystem_ops::WRITE_EFFECT,
        ),
        (ENV_FLAG, &grants.env, crate::environment_ops::EFFECT),
    ] {
        if !values.is_empty() && !permits(module, effect) {
            return Some(refused(format!(
                "`{flag}`{}{effect}{}",
                NO_PERMIT[0], NO_PERMIT[1]
            )));
        }
    }
    let random = crate::random_ops::permitted(module);
    if let Some(budget) = grants.random {
        if !random {
            return Some(refused(format!(
                "`{RANDOM_FLAG}`{}{}{}",
                NO_PERMIT[0],
                crate::random_ops::EFFECT,
                NO_PERMIT[1]
            )));
        }
        if !(1..=crate::random_ops::MAX_BUDGET_BYTES).contains(&budget) {
            return Some(refused(MISSING_RANDOM));
        }
    }
    if grants.read.len() + grants.write.len() > MAX_DIRECTORIES || grants.env.len() > MAX_NAMES {
        return Some(refused(TOO_MANY));
    }
    if let Some(name) = grants
        .env
        .iter()
        .find(|name| name.is_empty() || name.contains('=') || name.contains('\0'))
    {
        return Some(refused(unnamed(name)));
    }
    if permits(module, crate::filesystem_ops::WRITE_EFFECT) && grants.write.is_empty() {
        return Some(refused(MISSING_WRITE));
    }
    if permits(module, crate::environment_ops::EFFECT) && grants.env.is_empty() {
        return Some(refused(MISSING_ENV));
    }
    if random && grants.random.is_none() {
        return Some(refused(MISSING_RANDOM));
    }
    None
}

fn unnamed(value: &str) -> String {
    format!("`{ENV_FLAG} {value}` does not name one variable")
}

/// Whether no flag grants the directory with this resolved name.
#[cfg(unix)]
fn withheld(resolved: &std::path::Path) -> bool {
    resolved.parent().is_none() || resolved.starts_with("/dev") || resolved.starts_with("/proc")
}

#[cfg(unix)]
fn unopened(flag: &str, written: &str) -> String {
    refused(format!("cannot open the directory of `{flag} {written}`"))
}

/// The granted variables that are set, or why the run does not start. `None`
/// for a module that does not permit reading the environment.
pub fn environment(
    module: &[String],
    grants: &Grants,
) -> Result<Option<EnvironmentSnapshot>, String> {
    if !permits(module, crate::environment_ops::EFFECT) {
        return Ok(None);
    }
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut bytes = 0usize;
    for name in &grants.env {
        if name.is_empty() || name.contains('=') || name.contains('\0') {
            return Err(refused(unnamed(name)));
        }
        if entries.iter().any(|(earlier, _)| earlier == name) {
            continue;
        }
        let Some(value) = std::env::var_os(name) else {
            continue;
        };
        let value = value
            .into_string()
            .map_err(|_| refused(format!("the value of `{name}` is not UTF-8 text")))?;
        bytes = bytes.saturating_add(name.len()).saturating_add(value.len());
        if bytes > MAX_ENVIRONMENT_BYTES {
            return Err(refused(TOO_LONG));
        }
        entries.push((name.clone(), value));
    }
    EnvironmentSnapshot::from_entries(entries)
        .map(Some)
        .map_err(|_| refused(TOO_LONG))
}

#[cfg(unix)]
pub use files::GrantedFiles;

#[cfg(unix)]
mod files {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use super::{
        below, directory_text, permits, refused, unopened, withheld, Grants, READ_FLAG, WITHHELD,
        WRITE_FLAG,
    };
    use crate::filesystem_provider::{
        validate_path, FileAccess, FileFailure, FileProvider, ScopedFileProvider,
    };

    struct Directory {
        text: Vec<u8>,
        writes: bool,
        scope: ScopedFileProvider,
    }

    /// The files of one run: what lies below the current directory, to read,
    /// when the module permits `fs.read`, and the directories of its flags.
    pub struct GrantedFiles {
        current: Option<ScopedFileProvider>,
        directories: Vec<Directory>,
    }

    impl GrantedFiles {
        /// Open every directory once, or say which flag names none.
        pub fn open(module: &[String], grants: &Grants) -> Result<Self, String> {
            let current = permits(module, crate::filesystem_ops::READ_EFFECT)
                .then(|| {
                    let root = std::env::current_dir().ok()?;
                    ScopedFileProvider::open(root, FileAccess::ReadOnly).ok()
                })
                .flatten();
            let mut directories = Vec::new();
            for (flag, values, writes) in [
                (READ_FLAG, &grants.read, false),
                (WRITE_FLAG, &grants.write, true),
            ] {
                for written in values {
                    let text = directory_text(written);
                    let access = if writes {
                        FileAccess::WriteOnly
                    } else {
                        FileAccess::ReadOnly
                    };
                    let named = if text.is_empty() { "/" } else { text };
                    let named = Path::new(OsStr::from_bytes(named.as_bytes()));
                    // An empty value names nothing; only slashes name the root.
                    let resolved = (!written.is_empty()
                        && text.len() <= crate::filesystem_provider::MAX_PATH_BYTES
                        && !text.contains('\0'))
                    .then(|| std::fs::canonicalize(named).ok())
                    .flatten()
                    .ok_or_else(|| unopened(flag, written))?;
                    if withheld(&resolved) {
                        return Err(refused(format!("`{flag} {written}{WITHHELD}")));
                    }
                    let scope = ScopedFileProvider::open_named(named, access)
                        .map_err(|_| unopened(flag, written))?;
                    directories.push(Directory {
                        text: text.as_bytes().to_vec(),
                        writes,
                        scope,
                    });
                }
            }
            Ok(Self {
                current,
                directories,
            })
        }

        /// The text of each directory, as a path of the program begins.
        pub fn texts(&self) -> Vec<Vec<u8>> {
            self.directories
                .iter()
                .map(|directory| directory.text.clone())
                .collect()
        }

        /// The scope that answers `path` and the path below it: the first
        /// directory of the kind whose text the path begins with, else the
        /// current directory, to read only.
        fn route<'p>(
            &mut self,
            path: &'p [u8],
            writes: bool,
        ) -> Result<(&mut ScopedFileProvider, &'p [u8]), FileFailure> {
            let found = self.directories.iter().position(|directory| {
                directory.writes == writes && below(&directory.text, path).is_some()
            });
            if let Some(index) = found {
                let directory = &mut self.directories[index];
                let rest = below(&directory.text, path).ok_or(FileFailure::InvalidPath)?;
                validate_path(rest)?;
                return Ok((&mut directory.scope, rest));
            }
            validate_path(path)?;
            if writes {
                return Err(FileFailure::AuthorityDenied);
            }
            self.current
                .as_mut()
                .map(|current| (current, path))
                .ok_or(FileFailure::AuthorityDenied)
        }
    }

    impl FileProvider for GrantedFiles {
        fn read(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
            let (scope, rest) = self.route(path, false)?;
            scope.read(rest, max)
        }

        fn write_new(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
            let (scope, rest) = self.route(path, true)?;
            scope.write_new(rest, data)
        }

        fn write_atomic(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
            let (scope, rest) = self.route(path, true)?;
            scope.write_atomic(rest, data)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn a_path_is_below_a_directory_by_its_text_alone() {
        assert_eq!(below(b"out", b"out/a.txt"), Some(&b"a.txt"[..]));
        assert_eq!(below(b"", b"/etc/hosts"), Some(&b"etc/hosts"[..]));
        assert_eq!(below(b"out", b"out/"), Some(&b""[..]));
        assert_eq!(below(b"out", b"out"), None);
        assert_eq!(below(b"out", b"outer/a.txt"), None);
        assert_eq!(below(b"out", b"./out/a.txt"), None);
        assert_eq!(directory_text("out///"), "out");
        assert_eq!(directory_text("/"), "");
    }

    #[test]
    fn a_flag_never_adds_a_permit_and_a_permit_needs_its_flag() {
        let reads = strings(&["fs.read", "process.stdout.write"]);
        let writes = strings(&["fs.write", "process.stdout.write"]);
        let names = strings(&["process.environment.read"]);
        assert!(!selects(&reads));
        assert!(selects(&writes) && selects(&names));
        assert!(!selects(&strings(&["fs.write", "net.connect"])));
        let grants = |read: &[&str], write: &[&str], env: &[&str]| Grants {
            read: strings(read),
            write: strings(write),
            env: strings(env),
            random: None,
        };
        assert_eq!(refusal(&reads, &Grants::default()), None);
        assert_eq!(refusal(&reads, &grants(&["d"], &[], &[])), None);
        for (module, given, part) in [
            (
                &reads,
                grants(&[], &["d"], &[]),
                "does not permit `fs.write`",
            ),
            (
                &reads,
                grants(&[], &[], &["N"]),
                "does not permit `process.environment.read`",
            ),
            (
                &writes,
                grants(&["d"], &["d"], &[]),
                "does not permit `fs.read`",
            ),
            (&writes, Grants::default(), "`--allow-write <dir>`"),
            (&names, Grants::default(), "`--allow-env NAME`"),
            (
                &names,
                grants(&[], &[], &["A=b"]),
                "does not name one variable",
            ),
            (
                &names,
                grants(&[], &[], &[""]),
                "does not name one variable",
            ),
        ] {
            let refused = refusal(module, &given).unwrap();
            assert!(
                refused.starts_with(REFUSAL) && refused.contains(part),
                "{refused}"
            );
        }
        assert_eq!(
            grants(&["a"], &["b"], &["N"]).arguments(),
            strings(&[
                "--allow-read",
                "a",
                "--allow-write",
                "b",
                "--allow-env",
                "N",
                "--"
            ])
        );
        assert!(Grants::default().arguments().is_empty());
    }
}
