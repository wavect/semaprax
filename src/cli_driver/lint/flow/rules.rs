//! Source kinds, sink kinds and the rules that join them.
//!
//! The walk and the summaries know no operation by name. To follow another kind
//! of text, add a [`SourceKind`]; to watch another destination, add a
//! [`SinkKind`]; to report a new pair, add a [`Rule`] and call
//! [`collect`](super::collect) with it.
use super::Op;

/// How checked code calls an operation.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::cli_driver::lint) enum At<'a> {
    Host(Op),
    /// The identity of a compiler-owned or library function.
    Function(&'a str),
}

/// An operation whose result is text from outside the program.
pub(in crate::cli_driver::lint) struct SourceKind {
    pub(super) at: At<'static>,
    pub(super) name: &'static str,
    /// What the text is, as the warning says it.
    pub(super) what: &'static str,
    pub(super) help: &'static str,
}

/// One argument through which text takes effect outside the program. An
/// operation with two such arguments has two entries.
pub(in crate::cli_driver::lint) struct SinkKind {
    pub(super) at: At<'static>,
    pub(super) argument: usize,
    pub(super) name: &'static str,
    /// Where the text goes, as the warning says it.
    pub(super) target: &'static str,
}

/// Text from any of `sources` must not reach any of `sinks`.
pub(in crate::cli_driver::lint) struct Rule {
    pub(super) code: &'static str,
    /// Most important first: a finding names its first kind.
    pub(super) sources: &'static [SourceKind],
    pub(super) sinks: &'static [SinkKind],
}

const fn sink(
    at: At<'static>,
    argument: usize,
    name: &'static str,
    target: &'static str,
) -> SinkKind {
    SinkKind {
        at,
        argument,
        name,
        target,
    }
}

/// Environment text in an output. The number of entries is not such text. A
/// path, host or URL is not output data and stays unreported.
pub(in crate::cli_driver::lint) static ENVIRONMENT: Rule = Rule {
    code: "SPX-LINT010",
    sources: &[
        SourceKind {
            at: At::Host(Op::EnvValueUtf8),
            name: "env_value_utf8",
            what: "environment value",
            help: "environment values often hold secrets: write a fixed text or a property such as the length; for an intended output, put `@audit(\"reason\")` before a statement that is only this call",
        },
        SourceKind {
            at: At::Host(Op::EnvNameUtf8),
            name: "env_name_utf8",
            what: "environment name",
            help: "only the name is written, not its value, but names show which secrets exist: write a fixed text; for an intended output, put `@audit(\"reason\")` before a statement that is only this call",
        },
    ],
    sinks: &[
        sink(At::Function("core.host.stdout-write"), 0, "stdout_write", "standard output"),
        sink(At::Host(Op::StdoutAppend), 0, "stdout_append", "standard output"),
        sink(At::Host(Op::StderrWrite), 0, "stderr_write", "standard error"),
        sink(At::Host(Op::StderrAppend), 0, "stderr_append", "standard error"),
        sink(At::Host(Op::FileWriteNew), 2, "file_write_new", "a file"),
        sink(At::Host(Op::FileWriteAtomic), 2, "file_write_atomic", "a file"),
        sink(At::Host(Op::FileWriteAtomicChecked), 2, "file_write_atomic_checked", "a file"),
        sink(At::Host(Op::NetSend), 1, "net_send", "the network"),
        sink(At::Host(Op::HttpsPost), 1, "https_post", "the network"),
    ],
};
