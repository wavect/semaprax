/// Selected held file with v28 resources and 256 raw application arguments.
pub const PROJECT_PROFILE_SOURCE_COMMAND_SELECTED_FILE_RESOURCE_V1: &str =
    "source-command.selected-file.resource-output.v1";
pub const PROJECT_SOURCE_COMMAND_SELECTED_FILE_RESOURCE_INPUT_V1: &str =
    "argv-utf8-256+selected-file.follow.v1";
pub const PROJECT_SCHEMA_V34: &str = "semaprax.project.v34";
/// Invocation-selected held file with lazy acquisition and explicit follow policy.
pub const PROJECT_PROFILE_SOURCE_COMMAND_SELECTED_FILE_V1: &str = "source-command.selected-file.v1";
pub const PROJECT_SOURCE_COMMAND_SELECTED_FILE_INPUT_V1: &str = "argv-utf8+selected-file.follow.v1";
pub const PROJECT_SCHEMA_V33: &str = "semaprax.project.v33";
pub const PROJECT_PROFILE_ENVIRONMENT_IO_V1: &str = "environment-io.v1";
pub const PROJECT_PROFILE_PROCESS_IO_V1: &str = "process-io.v1";
/// Native argv and read-only text-file command with linked source dependencies.
pub const PROJECT_PROFILE_SOURCE_COMMAND_V1: &str = "source-command.v1";
pub const PROJECT_SOURCE_COMMAND_INPUT_V1: &str = "argv-utf8+file-text.v1";
/// Native source command with a larger heap-backed String/output envelope.
pub const PROJECT_PROFILE_SOURCE_COMMAND_RESOURCE_OUTPUT_V1: &str =
    "source-command.resource-output.v1";
pub const PROJECT_ENVIRONMENT_CAPABILITIES_V1: [&str; 5] = [
    "process.args.read",
    "process.environment.read",
    "process.stderr.write",
    "process.stdin.read",
    "process.stdout.write",
];
pub(crate) fn valid_environment_capabilities(values: &[String]) -> bool {
    values.iter().any(|v| v == "process.environment.read")
        && values
            .iter()
            .all(|v| PROJECT_ENVIRONMENT_CAPABILITIES_V1.contains(&v.as_str()))
        && values.windows(2).all(|v| v[0] < v[1])
}
pub const PROJECT_PROCESS_CAPABILITIES_V1: [&str; 6] = [
    "process.args.read",
    "process.environment.read",
    "process.execute",
    "process.stderr.write",
    "process.stdin.read",
    "process.stdout.write",
];
pub(crate) fn valid_process_capabilities(values: &[String]) -> bool {
    values.iter().any(|v| v == "process.execute")
        && values
            .iter()
            .all(|v| PROJECT_PROCESS_CAPABILITIES_V1.contains(&v.as_str()))
        && values.windows(2).all(|v| v[0] < v[1])
}

/// Additive Project profile names. The manifest schema selects exactly one
/// profile; downstream consumers receive this closed enum rather than infer
/// authority from a schema string or boolean flag.
pub const PROJECT_PROFILE_USEFUL_TEXT_CONSUMER_V1: &str = "useful-text-consumer.v1";
pub const PROJECT_PROFILE_USEFUL_DATA_V2: &str = "useful-data.v2";
pub const PROJECT_PROFILE_USEFUL_DATA_V1: &str = "useful-data.v1";
pub const PROJECT_PROFILE_USEFUL_DATA_COMMAND_V1: &str = "useful-data-command.v1";
pub const PROJECT_PROFILE_USEFUL_DATA_COMMAND_V2: &str = "useful-data-command.v2";
pub const PROJECT_PROFILE_LANGUAGE_COMMAND_IO_V1: &str = "language-command-io.v1";
/// Explicit native command profile with invocation-owned streaming stdin.
pub const PROJECT_PROFILE_STDIN_STREAM_COMMAND_IO_V1: &str = "language-command-io.stream.v1";
pub const PROJECT_PROFILE_STDIN_STREAM_TEXT_COMMAND_IO_V1: &str =
    "language-command-io.stream-text.v1";
/// Native streaming command whose authenticated private helpers may borrow
/// compiler-owned vectors of Copy scalars.
pub const PROJECT_PROFILE_STDIN_STREAM_DATA_COMMAND_IO_V1: &str =
    "language-command-io.stream-data.v1";
pub const PROJECT_PROFILE_STDIN_STREAM_DATA_COMMAND_IO_V2: &str =
    "language-command-io.stream-data.v2";
pub const PROJECT_PROFILE_STDIN_STREAM_OWNED_DATA_COMMAND_IO_V1: &str =
    "language-command-io.owned-data.v1";
/// Successor native command profile for bounded nested collection records.
pub const PROJECT_PROFILE_STDIN_STREAM_COLLECTION_RECORD_COMMAND_IO_V1: &str =
    "language-command-io.collection-record.v1";
/// Semantic Project schema selected by the collection-record command profile.
pub const PROJECT_SCHEMA_V31: &str = "semaprax.project.v31";
/// Successor native command profile for bounded nested outcomes.
pub const PROJECT_PROFILE_STDIN_STREAM_NESTED_OUTCOME_COMMAND_IO_V1: &str =
    "language-command-io.nested-outcome.v1";
/// Semantic Project schema selected by the nested-outcome command profile.
pub const PROJECT_SCHEMA_V32: &str = "semaprax.project.v32";
pub const PROJECT_PROFILE_STDIN_STREAM_COMMAND_IO_V2: &str = "language-command-io.stream.v2";
pub const PROJECT_PROFILE_LINE_COMMAND_IO_V1: &str = "line-command-io.v1";
pub const PROJECT_PROFILE_NETWORK_COMMAND_IO_V1: &str = "network-command-io.v1";
pub const PROJECT_PROFILE_FILESYSTEM_IO_V2: &str = "filesystem-io.v2";
pub const PROJECT_PROFILE_FILESYSTEM_IO_V3: &str = "filesystem-io.v3";
pub const PROJECT_PROFILE_FILESYSTEM_IO_V1: &str = "filesystem-io.v1";
pub const PROJECT_FILESYSTEM_CAPABILITIES_V1: [&str; 2] = ["fs.read", "fs.write"];
pub const PROJECT_PROFILE_HTTPS_COMMAND_IO_V1: &str = "https-command-io.v1";
pub const PROJECT_PROFILE_OWNED_DATA_API_V1: &str = "owned-data-api.v1";
pub const PROJECT_PROFILE_FLAT_OWNED_RECORD_API_V1: &str = "flat-owned-record-api.v1";
pub const PROJECT_PROFILE_OWNED_UTF8_API_V1: &str = "owned-utf8-api.v1";
pub const PROJECT_PROFILE_NESTED_OWNED_RECORD_API_V1: &str = "nested-owned-record-api.v1";
/// Compiler-owned public-generic endpoint admission for the future Core Wasm
/// provider artifact. This profile currently retains verified endpoint facts
/// only; it does not make a Wasm build or runtime route available.
pub const PROJECT_PROFILE_PUBLIC_GENERIC_WASM_PROVIDER_V1: &str =
    crate::public_generic_abi::compiler_endpoint::PUBLIC_GENERIC_WASM_PROVIDER_PROFILE;
/// Interpreter-only, caller-executor source Future selection.
pub const PROJECT_PROFILE_SOURCE_LOCAL_FUTURE_V1: &str = "source-local-future.v1";
/// One closed RI-13 profile: the source-local Future route plus the exact
/// authenticated Regex/Url native-Rust dependency pair.
pub const PROJECT_PROFILE_SOURCE_LOCAL_FUTURE_INDEXED_RUST_V1: &str =
    "source-local-future-indexed-rust.v1";

/// Frozen Project-v4 semantic stdout authority.
pub const PROJECT_COMMAND_STDOUT_CAPABILITY: &str = "process.stdout.write";
/// Fixed-adapter authorities admitted only by Project v5.
pub const PROJECT_COMMAND_ARGS_READ_CAPABILITY: &str = "process.args.read";
pub const PROJECT_COMMAND_STDERR_WRITE_CAPABILITY: &str = "process.stderr.write";
pub const PROJECT_COMMAND_STDIN_READ_CAPABILITY: &str = "process.stdin.read";
pub const PROJECT_COMMAND_ADAPTER_CAPABILITIES_V2: [&str; 4] = [
    PROJECT_COMMAND_ARGS_READ_CAPABILITY,
    PROJECT_COMMAND_STDERR_WRITE_CAPABILITY,
    PROJECT_COMMAND_STDIN_READ_CAPABILITY,
    PROJECT_COMMAND_STDOUT_CAPABILITY,
];
/// Fixed authority inventory admitted only by Project v12. Network authority
/// stays inert until a native socket provider or an invocation-owned fixture
/// provider is explicitly supplied by the host.
pub const PROJECT_NETWORK_COMMAND_CAPABILITIES_V1: [&str; 7] = [
    "network.connect",
    "network.read",
    "network.write",
    PROJECT_COMMAND_ARGS_READ_CAPABILITY,
    PROJECT_COMMAND_STDERR_WRITE_CAPABILITY,
    PROJECT_COMMAND_STDIN_READ_CAPABILITY,
    PROJECT_COMMAND_STDOUT_CAPABILITY,
];

/// Fixed Project-v13 authority inventory. HTTPS is one complete provider
/// operation; raw socket, TLS-key, listen, and accept authority are absent.
pub const PROJECT_HTTPS_COMMAND_CAPABILITIES_V1: [&str; 5] = [
    "network.http",
    PROJECT_COMMAND_ARGS_READ_CAPABILITY,
    PROJECT_COMMAND_STDERR_WRITE_CAPABILITY,
    PROJECT_COMMAND_STDIN_READ_CAPABILITY,
    PROJECT_COMMAND_STDOUT_CAPABILITY,
];

/// Exact fixed input adapter selected by Project v5.
pub const PROJECT_COMMAND_INPUT_V1: &str = "stdin-bytes+one-utf8-arg.v1";
/// Exact immutable invocation snapshot selected only by Project v6.
pub const PROJECT_LANGUAGE_COMMAND_INPUT_V1: &str = "argv-utf8+stdin-bytes.v1";
/// Exact chunked stdin input route selected by Project v23-v25 and v27.
pub const PROJECT_LANGUAGE_COMMAND_STREAM_INPUT_V1: &str = "argv-utf8+stdin-stream.v1";

/// One exact Project profile selected by the manifest schema. This enum is the
/// authority passed to project linking and backend preparation; callers must
/// not infer profile semantics from a schema comparison or boolean flag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectProfile {
    ScalarV1,
    UsefulTextConsumerV1,
    UsefulDataV1,
    UsefulDataV2,
    UsefulDataCommandV1,
    UsefulDataCommandV2,
    LanguageCommandIoV1,
    StdinStreamCommandIoV1,
    StdinStreamCommandIoV2,
    StdinStreamTextCommandIoV1,
    StdinStreamDataCommandIoV1,
    StdinStreamDataCommandIoV2,
    StdinStreamOwnedDataCommandIoV1,
    StdinStreamCollectionRecordCommandIoV1,
    StdinStreamNestedOutcomeCommandIoV1,
    LineCommandIoV1,
    NetworkCommandIoV1,
    HttpsCommandIoV1,
    FilesystemIoV1,
    FilesystemIoV2,
    FilesystemIoV3,
    EnvironmentIoV1,
    ProcessIoV1,
    SourceCommandV1,
    SourceCommandSelectedFileV1,
    SourceCommandSelectedFileResourceV1,
    SourceCommandResourceOutputV1,
    OwnedDataApiV1,
    FlatOwnedRecordApiV1,
    OwnedUtf8ApiV1,
    NestedOwnedRecordApiV1,
    PublicGenericWasmProviderV1,
    SourceLocalFutureV1,
    SourceLocalFutureIndexedRustV1,
}

impl ProjectProfile {
    pub const fn is_stdin_stream(self) -> bool {
        matches!(
            self,
            Self::StdinStreamCommandIoV1
                | Self::StdinStreamCommandIoV2
                | Self::StdinStreamTextCommandIoV1
                | Self::StdinStreamDataCommandIoV1
                | Self::StdinStreamDataCommandIoV2
                | Self::StdinStreamOwnedDataCommandIoV1
                | Self::StdinStreamCollectionRecordCommandIoV1
                | Self::StdinStreamNestedOutcomeCommandIoV1
        )
    }
    /// Profiles whose manifest may list exact local package subjects in
    /// `[dependency-sources]`. This selects no Rust crate, test package or
    /// capability; each of those keeps its own check.
    pub(crate) const fn admits_dependency_sources(self) -> bool {
        matches!(self, Self::ScalarV1 | Self::StdinStreamOwnedDataCommandIoV1)
    }
    pub(crate) const fn is_filesystem(self) -> bool {
        matches!(
            self,
            Self::FilesystemIoV1 | Self::FilesystemIoV2 | Self::FilesystemIoV3
        )
    }
    pub(crate) const fn uses_useful_data_exports(self) -> bool {
        matches!(self, Self::UsefulDataV1 | Self::UsefulDataV2)
    }
    /// Profiles without a command or a host: their entry `main` and their tests
    /// are pure functions of the linked program.
    pub(crate) const fn is_library(self) -> bool {
        matches!(
            self,
            Self::ScalarV1
                | Self::UsefulTextConsumerV1
                | Self::UsefulDataV1
                | Self::UsefulDataV2
                | Self::OwnedDataApiV1
                | Self::FlatOwnedRecordApiV1
                | Self::OwnedUtf8ApiV1
                | Self::NestedOwnedRecordApiV1
        )
    }
    pub(crate) const fn is_owned_api(self) -> bool {
        matches!(
            self,
            Self::UsefulDataV2
                | Self::FilesystemIoV1
                | Self::FilesystemIoV2
                | Self::FilesystemIoV3
                | Self::EnvironmentIoV1
                | Self::ProcessIoV1
                | Self::SourceCommandV1
                | Self::SourceCommandSelectedFileV1
                | Self::SourceCommandSelectedFileResourceV1
                | Self::SourceCommandResourceOutputV1
                | Self::OwnedDataApiV1
                | Self::FlatOwnedRecordApiV1
                | Self::OwnedUtf8ApiV1
                | Self::NestedOwnedRecordApiV1
                | Self::PublicGenericWasmProviderV1
                | Self::SourceLocalFutureV1
                | Self::SourceLocalFutureIndexedRustV1
        )
    }

    pub(crate) const fn is_source_local_future(self) -> bool {
        matches!(
            self,
            Self::SourceLocalFutureV1 | Self::SourceLocalFutureIndexedRustV1
        )
    }

    pub(crate) const fn is_source_command(self) -> bool {
        matches!(
            self,
            Self::SourceCommandV1
                | Self::SourceCommandSelectedFileV1
                | Self::SourceCommandSelectedFileResourceV1
                | Self::SourceCommandResourceOutputV1
        )
    }

    pub const fn name(self) -> Option<&'static str> {
        match self {
            Self::ScalarV1 => None,
            Self::UsefulTextConsumerV1 => Some(PROJECT_PROFILE_USEFUL_TEXT_CONSUMER_V1),
            Self::UsefulDataV2 => Some(PROJECT_PROFILE_USEFUL_DATA_V2),
            Self::UsefulDataV1 => Some(PROJECT_PROFILE_USEFUL_DATA_V1),
            Self::UsefulDataCommandV1 => Some(PROJECT_PROFILE_USEFUL_DATA_COMMAND_V1),
            Self::UsefulDataCommandV2 => Some(PROJECT_PROFILE_USEFUL_DATA_COMMAND_V2),
            Self::LanguageCommandIoV1 => Some(PROJECT_PROFILE_LANGUAGE_COMMAND_IO_V1),
            Self::StdinStreamCommandIoV1 => Some(PROJECT_PROFILE_STDIN_STREAM_COMMAND_IO_V1),
            Self::StdinStreamCommandIoV2 => Some(PROJECT_PROFILE_STDIN_STREAM_COMMAND_IO_V2),
            Self::StdinStreamTextCommandIoV1 => {
                Some(PROJECT_PROFILE_STDIN_STREAM_TEXT_COMMAND_IO_V1)
            }
            Self::StdinStreamDataCommandIoV1 => {
                Some(PROJECT_PROFILE_STDIN_STREAM_DATA_COMMAND_IO_V1)
            }
            Self::StdinStreamDataCommandIoV2 => {
                Some(PROJECT_PROFILE_STDIN_STREAM_DATA_COMMAND_IO_V2)
            }
            Self::StdinStreamOwnedDataCommandIoV1 => {
                Some(PROJECT_PROFILE_STDIN_STREAM_OWNED_DATA_COMMAND_IO_V1)
            }
            Self::StdinStreamCollectionRecordCommandIoV1 => {
                Some(PROJECT_PROFILE_STDIN_STREAM_COLLECTION_RECORD_COMMAND_IO_V1)
            }
            Self::StdinStreamNestedOutcomeCommandIoV1 => {
                Some(PROJECT_PROFILE_STDIN_STREAM_NESTED_OUTCOME_COMMAND_IO_V1)
            }
            Self::LineCommandIoV1 => Some(PROJECT_PROFILE_LINE_COMMAND_IO_V1),
            Self::NetworkCommandIoV1 => Some(PROJECT_PROFILE_NETWORK_COMMAND_IO_V1),
            Self::EnvironmentIoV1 => Some(PROJECT_PROFILE_ENVIRONMENT_IO_V1),
            Self::ProcessIoV1 => Some(PROJECT_PROFILE_PROCESS_IO_V1),
            Self::SourceCommandV1 => Some(PROJECT_PROFILE_SOURCE_COMMAND_V1),
            Self::SourceCommandSelectedFileResourceV1 => {
                Some(PROJECT_PROFILE_SOURCE_COMMAND_SELECTED_FILE_RESOURCE_V1)
            }
            Self::SourceCommandSelectedFileV1 => {
                Some(PROJECT_PROFILE_SOURCE_COMMAND_SELECTED_FILE_V1)
            }
            Self::SourceCommandResourceOutputV1 => {
                Some(PROJECT_PROFILE_SOURCE_COMMAND_RESOURCE_OUTPUT_V1)
            }
            Self::FilesystemIoV2 => Some(PROJECT_PROFILE_FILESYSTEM_IO_V2),
            Self::FilesystemIoV3 => Some(PROJECT_PROFILE_FILESYSTEM_IO_V3),
            Self::FilesystemIoV1 => Some(PROJECT_PROFILE_FILESYSTEM_IO_V1),
            Self::HttpsCommandIoV1 => Some(PROJECT_PROFILE_HTTPS_COMMAND_IO_V1),
            Self::OwnedDataApiV1 => Some(PROJECT_PROFILE_OWNED_DATA_API_V1),
            Self::FlatOwnedRecordApiV1 => Some(PROJECT_PROFILE_FLAT_OWNED_RECORD_API_V1),
            Self::OwnedUtf8ApiV1 => Some(PROJECT_PROFILE_OWNED_UTF8_API_V1),
            Self::NestedOwnedRecordApiV1 => Some(PROJECT_PROFILE_NESTED_OWNED_RECORD_API_V1),
            Self::PublicGenericWasmProviderV1 => {
                Some(PROJECT_PROFILE_PUBLIC_GENERIC_WASM_PROVIDER_V1)
            }
            Self::SourceLocalFutureV1 => Some(PROJECT_PROFILE_SOURCE_LOCAL_FUTURE_V1),
            Self::SourceLocalFutureIndexedRustV1 => {
                Some(PROJECT_PROFILE_SOURCE_LOCAL_FUTURE_INDEXED_RUST_V1)
            }
        }
    }
}
