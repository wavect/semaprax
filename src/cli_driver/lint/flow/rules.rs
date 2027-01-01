//! Source kinds, sink kinds and the rules that join them.
//!
//! The walk and the summaries know no operation by name. To follow another kind
//! of text, add a [`SourceKind`]; to watch another destination, add a
//! [`SinkKind`]; to report a new pair, add a [`Rule`] to the list in
//! [`collect_all`](super::collect_all). A rule lists the conditions that make
//! its text harmless in its [`Sanitizers`].
use super::Op;

/// How checked code calls an operation.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(in super::super) enum At<'a> {
    Host(Op),
    /// The identity of a compiler-owned or library function.
    Function(&'a str),
}

/// An operation whose result is text from outside the program.
pub(in super::super) struct SourceKind {
    pub(super) at: At<'static>,
    pub(super) name: &'static str,
    /// What the text is, as the warning says it.
    pub(super) what: &'static str,
    pub(super) help: &'static str,
}

/// One argument through which text takes effect outside the program. An
/// operation with two such arguments has two entries.
pub(in super::super) struct SinkKind {
    pub(super) at: At<'static>,
    pub(super) argument: usize,
    pub(super) name: &'static str,
    /// Where the text goes, as the warning says it.
    pub(super) target: &'static str,
}

/// Text from any of `sources` must not reach any of `sinks`.
pub(in super::super) struct Rule {
    pub(in super::super) code: &'static str,
    /// Most important first: a finding names its first kind.
    pub(super) sources: &'static [SourceKind],
    pub(super) sinks: &'static [SinkKind],
    pub(super) sanitizers: Sanitizers,
}

/// The checks on a text that end its flow where they hold. A binding is checked
/// in the branch that a condition selects, and after a branch that leaves; a
/// `bool` function whose true result implies such a condition for a parameter
/// is a check of the same kind.
pub(in super::super) struct Sanitizers {
    /// `==` or `!=` against a literal.
    pub(super) comparison: bool,
    /// Lookups whose second argument is found among known values.
    pub(super) membership: &'static [At<'static>],
    /// Parses of the first argument into a number: the result carries no text,
    /// and the text is checked in the `Some` arm of a `match` on the call.
    pub(super) parse: &'static [At<'static>],
}

/// For a rule that no check can satisfy, such as one about secrecy.
const NO_SANITIZERS: Sanitizers = Sanitizers {
    comparison: false,
    membership: &[],
    parse: &[],
};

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
pub(in super::super) static ENVIRONMENT: Rule = Rule {
    code: "SPX-LINT010",
    // Comparing a secret does not make it safe to show.
    sanitizers: NO_SANITIZERS,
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

const fn input(at: At<'static>, name: &'static str) -> SourceKind {
    SourceKind {
        at,
        name,
        what: "text",
        help: "whoever supplies the text chooses what is opened, contacted or run: check the text first (compare it with the allowed values, find it in a set, or parse it as a number); for an intended use, put `@audit(\"reason\")` before a statement that is only this call",
    }
}

/// Unchecked input text that names what is opened, contacted or run. A request
/// body and the bytes sent to a peer are output, not a destination.
pub(in super::super) static INPUT: Rule = Rule {
    code: "SPX-LINT013",
    sanitizers: Sanitizers {
        comparison: true,
        membership: &[
            At::Function("core.collection.set.has.v2"),
            At::Function("core.collection.map.has.v2"),
            At::Function("core.map.has"),
        ],
        parse: &[At::Function("core.string.to_i64")],
    },
    sources: &[
        input(At::Host(Op::ArgUtf8), "arg_utf8"),
        input(At::Host(Op::EnvValueUtf8), "env_value_utf8"),
        input(At::Host(Op::EnvNameUtf8), "env_name_utf8"),
        input(At::Host(Op::StdinRead), "stdin_read"),
        input(At::Host(Op::FileRead), "file_read"),
        input(At::Function("core.host.file-read-text"), "file_read_text"),
        input(At::Host(Op::FileList), "file_list"),
        input(At::Host(Op::FileListChecked), "file_list_checked"),
        input(At::Host(Op::NetRecv), "net_recv"),
        input(At::Host(Op::HttpsGet), "https_get"),
        input(At::Host(Op::HttpsPost), "https_post"),
        input(At::Host(Op::HttpsGetRedirect), "https_get_redirect"),
        input(At::Host(Op::HttpsGetPublic), "https_get_public"),
        input(At::Host(Op::ProcessRun), "process_run"),
        input(At::Host(Op::ProcessRunChecked), "process_run_checked"),
        input(
            At::Function("core.stdin-stream.chunk"),
            "stdin_stream_chunk",
        ),
    ],
    sinks: &[
        sink(At::Host(Op::FileRead), 0, "file_read", "a file path"),
        sink(
            At::Function("core.host.file-read-text"),
            0,
            "file_read_text",
            "a file path",
        ),
        sink(
            At::Host(Op::FileWriteAtomicChecked),
            0,
            "file_write_atomic_checked",
            "a file path",
        ),
        sink(At::Host(Op::FileStat), 0, "file_stat", "a file path"),
        sink(At::Host(Op::FileList), 0, "file_list", "a file path"),
        sink(
            At::Host(Op::FileListChecked),
            0,
            "file_list_checked",
            "a file path",
        ),
        sink(
            At::Host(Op::FileCreateDir),
            0,
            "file_create_dir",
            "a file path",
        ),
        sink(At::Host(Op::FileRemove), 0, "file_remove", "a file path"),
        sink(
            At::Host(Op::FileWriteNew),
            0,
            "file_write_new",
            "a file path",
        ),
        sink(
            At::Host(Op::FileWriteAtomic),
            0,
            "file_write_atomic",
            "a file path",
        ),
        sink(
            At::Host(Op::FileWriteAtomicChecked),
            0,
            "file_write_atomic_checked",
            "a file path",
        ),
        sink(At::Host(Op::NetConnect), 0, "net_connect", "a host"),
        sink(At::Host(Op::NetTlsConnect), 0, "net_tls_connect", "a host"),
        sink(At::Host(Op::NetListen), 0, "net_listen", "a host"),
        sink(At::Host(Op::HttpsGet), 0, "https_get", "a URL"),
        sink(At::Host(Op::HttpsPost), 0, "https_post", "a URL"),
        sink(
            At::Host(Op::HttpsGetRedirect),
            0,
            "https_get_redirect",
            "a URL",
        ),
        sink(At::Host(Op::HttpsGetPublic), 0, "https_get_public", "a URL"),
        sink(
            At::Host(Op::ProcessRun),
            1,
            "process_run",
            "a command argument",
        ),
        sink(
            At::Host(Op::ProcessRun),
            3,
            "process_run",
            "the input of a command",
        ),
        sink(
            At::Host(Op::ProcessRunChecked),
            1,
            "process_run_checked",
            "a command argument",
        ),
        sink(
            At::Host(Op::ProcessRunChecked),
            3,
            "process_run_checked",
            "the input of a command",
        ),
    ],
};

/// Calls that put an argument into a vector, map, set, list or box. No rule
/// follows text into one; the lint pass counts the flows that end there.
pub(super) const STORES: &[&str] = &[
    "core.vec.push",
    "core.vec.set",
    "core.vec.replace",
    "core.vec.update-field.",
    "core.map.add",
    "core.map.set",
    "core.collection.map.add.",
    "core.collection.map.set.",
    "core.collection.set.insert.",
    "core.box.new",
    "core.list.cons",
];
