//! Shared expectations for the standalone and full help surfaces.
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use super::CLI_BINARY;

pub(super) const BANNER: &str = "SEMAPRAX — Meaning in. Verified machine code out.\n";
pub(super) const GUIDE_MAX_BYTES: usize = 2048;
pub(super) const DOCTOR_LINE: &str =
    "semaprax doctor [--profile <id>] [--target native|web|all] [--json]\n";
pub(super) const NEW_LINE: &str = "semaprax new <destination> [--name project-name] [--template calculator|library|service|stdin-stream-text|stdin-stream-data|stdin-stream-collection-record|source-command-file-text]\n";
pub(super) const PROJECT_SCAFFOLD_LINE: &str = "semaprax project-scaffold --name project-name [--template calculator|library|service|stdin-stream-text|stdin-stream-data|stdin-stream-collection-record|source-command-file-text] [--layout frozen|tables|current]\n";
pub(super) const LANGUAGE_TOPICS: &str = concat!(
    "Language topics:\n",
    "  workflow        Spend tokens on source, not on dumps\n",
    "  module          A complete file\n",
    "  scalars         Scalars and literals\n",
    "  control-flow    Control flow, mutation, contracts, effects\n",
    "  records         Records, variants, classes\n",
    "  ownership       Ownership and resources\n",
    "  strings         Strings and bytes\n",
    "  builtins        Compiler-owned functions\n",
    "  cli             Command-line programs\n",
    "  maps            String-keyed maps\n",
    "  lists           Lists and iterators\n",
    "  mistakes-code   Habits from other languages: diagnostic examples\n",
    "  mistakes-index  Habits from other languages: diagnostic index\n",
    "  web             Web applications\n",
    "  projects        Projects\n",
    "  json            JSON documents and cursors\n",
    "  specifications  Where the rules live\n",
);
pub(super) const DIAGNOSTIC_CODES: &str = concat!(
    "Common diagnostic codes:\n",
    "  SPX-P106 SPX-H006 SPX-T252 SPX-T203 SPX-G170 SPX-P003 SPX-P201 SPX-T205 SPX-T266 SPX-B104 SPX-F102 SPX-G171\n",
    "Fix: semaprax help diagnostic <code>\n",
    "All: semaprax help language mistakes-index\n",
);
pub(super) const DIAGNOSTIC_T208: &str = concat!(
    "SPX-T208\n",
    "wrote: index + 1 when index: usize\n",
    "fix: Default i64; index + 1usize\n",
);
pub(super) const DIAGNOSTIC_G171: &str = concat!(
    "SPX-G171\n",
    "wrote: resolved-core builder ledger refusal\n",
    "fix: Preserve behavior/caps; record source, requested/remaining/floor and compiler stage. Reduce source or optimize its compiler owner. Ledger bytes are not RSS/peak; do not infer unknowns.\n",
);
pub(super) const HELP_USAGE: &str = concat!(
    "Usage:\n",
    "  semaprax help <command>\n",
    "  semaprax help all\n",
    "  semaprax help diagnostic <SPX-code|codes>\n",
    "  semaprax help language\n",
    "  semaprax help language all\n",
    "  semaprax help language <topic|topics>\n",
    "  semaprax help language author:routes\n",
    "  semaprax help language author:<route>\n",
    "  semaprax help language author:find:<word>:<offset>\n",
    "  semaprax help language author:tasks\n",
    "  semaprax help language author:task:<task>:<Project-profile>:<target>:<offset>\n",
    "  semaprax help language find:<word>:<offset>\n",
    "  semaprax help library\n",
    "  semaprax help library all\n",
    "  semaprax help library <module|name|stable-id>\n",
    "  semaprax help shapes\n",
    "  semaprax help shapes kinds\n",
    "  semaprax help shapes <kind|stable-id|path#stable-id>\n"
);

pub(super) fn guide_commands(guide: &str) -> Vec<&str> {
    guide
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .map(|entry| entry.split_whitespace().next().unwrap())
        .collect()
}

pub(super) fn empty_working_directory() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let path = std::env::temp_dir().join(format!(
            "semaprax-cli-help-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("could not create {}: {error}", path.display()),
        }
    }
}

pub(super) fn invoke(arguments: &[&str]) -> (Output, PathBuf) {
    let directory = empty_working_directory();
    let output = Command::new(CLI_BINARY)
        .current_dir(&directory)
        .args(arguments)
        .output()
        .unwrap();
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
    (output, directory)
}

pub(super) fn help_output(arguments: &[&str]) -> Output {
    let (output, directory) = invoke(arguments);
    std::fs::remove_dir(directory).unwrap();
    output
}
