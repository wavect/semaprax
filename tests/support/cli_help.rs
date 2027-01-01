//! Shared expectations for the standalone and full help surfaces.
use std::path::PathBuf;
use std::process::{Command, Output};

#[path = "reserve_dir.rs"]
mod reserve_dir;

use super::CLI_BINARY;

const DEV_LINE: &str =
    "semaprax dev <semaprax.toml> --jsonl|--human [--interpreter|--source-agent]\n";
const EDITOR_LINE: &str = "semaprax editor-buffer query|format-edits|check|create <max-bytes>|sketch|sketch-batch|sketch-check|sketch-review <max-bytes> [--brief|--compact|--edits]|sketch-session <max-bytes> [--incremental]|complete <offset> <max-bytes>|hints <start> <end> <max-bytes>|hierarchy <stable-id> <max-bytes>|calls <stable-id> <incoming|outgoing> <max-bytes> [<cursor>]|calls-at <byte> <incoming|outgoing> <max-bytes> [<cursor>]|triage <max-bytes>|suggest <max-bytes>|preview <source-sha256> <candidate-sha256>|suggest-markers <max-bytes>|preview-markers <source-sha256> <candidate-sha256>|explain <offset> <max-bytes>|symbols|outline|at <byte>|at-batch <byte>...|local-references <byte>|local-rename <byte> [name]|member-rename <byte> [name]|rename <stable-id> <new-name>|compact-source <max-bytes>|compact-source-text <max-bytes>|compact-source-reversible <max-bytes>|compact-source-replay <source-sha256> <candidate-sha256>\n";
const CHECK_LINES: &[&str] = &[
    "semaprax check [<file>|<dir>|semaprax.toml|--manifest-path path] [--json]\n",
    "semaprax check <file> --diagnostics <1..128> [--code <SPX-code>] [--after <cursor>]\n",
    "semaprax check <file> --diagnostics runs [--code <SPX-code>] [--after <cursor>]\n",
    "semaprax check <project> --targets [--target <name>]\n",
    "semaprax check <project> --targets --target <native|web|wasm> --explain [--entry <stable-id>] [--revision <revision>] [--max-bytes N]\n",
    "semaprax check <file|project> --contract-verdict [--include-dependencies] [--require-proof] [--json]\n",
    "semaprax check --batch-json\n",
    "semaprax check <semaprax.toml> --preview-import [--if-inputs <sha256>] --json\n",
    "semaprax check <semaprax.toml> --overlay [--compare-cold] --json\n",
    "semaprax check <semaprax.toml> --overlay-session [--compare-cold] [--brief] --json\n",
    "semaprax check <semaprax.toml> --editor-project [--contracts] [--overlay|--if-revision <digest>] --json\n",
    "semaprax check <semaprax.toml> --editor-project [--contracts] --wide [--overlay] [--if-revision <revision>] --json\n",
    "semaprax check <semaprax.toml> --editor-project [--contracts] --session [--wide] --json\n",
    "semaprax check <file|project> --lint [--json]\n",
    "semaprax check <file|project> --lint --fatal-warnings [--json]\n",
    "semaprax check <file|project> --lint --frames [--json]\n",
    "semaprax check <file|project> --lint --prepends [--json]\n",
    "semaprax check <file> --lint --fix-plan [--json]\n",
    "semaprax check <file> --lint --fix-preview <source-sha256>\n",
    "semaprax check <file> --lint --review [--brief] --json\n",
    "semaprax check <file> --lint --review <--summary|--lines>\n",
    "semaprax check <file> --lint --rename-plan --json\n",
    "semaprax check <file> --lint --rename-preview <source-sha256>\n",
    "semaprax check <file.md> --examples [--run] [--json]\n",
    "semaprax check <file|project> --type-detail [--json]\n",
    "semaprax check --readable [<dir>|semaprax.toml|--manifest-path path] [--json]\n",
    "semaprax check [<file>|<dir>|semaprax.toml|--manifest-path path] [--lint [--fatal-warnings]] --sarif\n",
    "semaprax check --verdict-json\n",
    "semaprax check --triage-json\n",
    "semaprax check --brief-json\n",
    "semaprax check --fs-readonly-json\n",
    "semaprax check --edits-json [--multi] [--full|--summary]\n",
    "semaprax check --session-json [--verdict-json|--triage-json|--editor-json]\n",
];

pub(super) fn assert_catalog_prefix(help: &str) {
    let checks = CHECK_LINES.concat();
    assert!(help.starts_with(&format!(
        "{BANNER}\nUsage:\n{DEV_LINE}{EDITOR_LINE}{checks}"
    )));
    assert_eq!(help.matches(DEV_LINE).count(), 1);
    assert_eq!(help.matches(EDITOR_LINE).count(), 1);
    assert_eq!(help.matches("\nsemaprax check ").count(), CHECK_LINES.len());
}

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
    "  SPX-P106 SPX-T203 SPX-H006 SPX-T252 SPX-G170 SPX-P003 SPX-T204 SPX-T205 SPX-T208 SPX-T266 SPX-T274 SPX-T281\n",
    "Fix: semaprax help diagnostic <code>\n",
    "All: semaprax help language mistakes-index\n",
);
pub(super) const DIAGNOSTIC_T208: &str = concat!(
    "SPX-T208\n",
    "wrote: index + 1 when index: usize\n",
    "fix: Default i64; index + 1usize\n",
    "\n",
    "wrote: largest<bool>(true, false) when body uses a > b\n",
    "fix: largest<i64>(1, 2) works; bool has no > operator\n",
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
    reserve_dir::reserve_in(&std::env::temp_dir(), "cli-help")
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
