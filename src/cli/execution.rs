use std::path::PathBuf;

use super::project::{
    is_project_manifest, normalize_project_path, resolve_positional, DEFAULT_MANIFEST,
};
use semaprax::interpreter::observation::MAX_CALL_EVENTS;

/// Row bound of `run --step-profile`.
const MAX_PROFILE_ROWS: usize = 1000;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ExecutionInput {
    Source(PathBuf),
    Project(PathBuf),
}

/// The recording of a policy run: a file to create, or one to follow.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum CommandJournalFile {
    Record { path: PathBuf, denials: bool },
    Replay { path: PathBuf, denials: bool },
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct CommandPolicy {
    pub(crate) path: PathBuf,
    pub(crate) caps: String,
    pub(crate) wasm: bool,
    pub(crate) preview: bool,
    pub(crate) journal: Option<CommandJournalFile>,
    pub(crate) deadline_ms: Option<u64>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct ExecutionOptions {
    pub(crate) command_policy: Option<CommandPolicy>,
    pub(crate) input: ExecutionInput,
    pub(crate) json: bool,
    pub(crate) summary: bool,
    /// `test --fail-undecided`: a law that is neither proved nor refuted fails.
    pub(crate) fail_undecided: bool,
    /// Report unreached functions and branches after the test result.
    pub(crate) coverage: bool,
    /// Print this many functions by interpreter steps after a run.
    pub(crate) step_profile: Option<usize>,
    /// Print the order of at most this many call events after a run.
    pub(crate) call_trace: Option<usize>,
    pub(crate) max_steps: Option<usize>,
    pub(crate) max_bytes: Option<usize>,
    pub(crate) native: bool,
    pub(crate) partition_account: Option<semaprax::interpreter::partition_source::RuntimeAccount>,
    pub(crate) fused_account: Option<semaprax::fused_source::RuntimeAccount>,
    pub(crate) native_test: Option<NativeTestLimits>,
    pub(crate) test_selection: Option<TestSelection>,
    /// Program arguments after `--`, passed to a single-file command-line
    /// program (`docs/TEXT-TOOLKIT-V1.md`).
    pub(crate) arguments: Vec<String>,
    /// What `--allow-read`, `--allow-write`, `--allow-env` and `--allow-random` grant a
    /// single-file command-line program (`semaprax::source_grants`).
    pub(crate) grants: semaprax::source_grants::Grants,
    /// An explicit provider value. Only a source permit grants clock access.
    pub(crate) fixed_clock_ms: Option<i64>,
    pub(crate) https: HttpsOptions,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct HttpsOptions {
    pub(crate) hosts: Vec<String>,
    pub(crate) fixture: Option<PathBuf>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct TestSelection {
    /// `--affected-by` targets; when present the named cases that can reach one run.
    pub(crate) affected_by: Vec<String>,
    pub(crate) brief: bool,
    pub(crate) lines: bool,
    pub(crate) decisions: bool,
    pub(crate) cases: Vec<String>,
    pub(crate) revision: Option<String>,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub(crate) struct NativeTestLimits {
    /// Run tests on declared inputs as Core Wasm instead of native programs.
    pub(crate) wasm: bool,
    pub(crate) collection_record_pure: bool,
    pub(crate) diagnostic_timing: bool,
    pub(crate) timeout_ms: u64,
    pub(crate) max_output_bytes: usize,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct NetworkRunOptions {
    pub(crate) manifest_path: PathBuf,
    pub(crate) fixture_path: PathBuf,
    pub(crate) arguments: Vec<String>,
    pub(crate) stdin_path: Option<PathBuf>,
    pub(crate) max_steps: Option<usize>,
}

pub(crate) fn parse_network_run(args: &[String]) -> Result<NetworkRunOptions, u8> {
    let mut positional = None::<PathBuf>;
    let mut manifest = None::<PathBuf>;
    let mut fixture = None::<PathBuf>;
    let mut arguments = Vec::new();
    let mut stdin_path = None::<PathBuf>;
    let mut max_steps = None;
    let mut index = 0;
    while index < args.len() {
        let option = args[index].as_str();
        match option {
            "--manifest-path" if manifest.is_none() => {
                manifest = Some(PathBuf::from(option_value(
                    args,
                    index,
                    "network-run",
                    option,
                )?));
                index += 2;
            }
            "--fixture" if fixture.is_none() => {
                fixture = Some(PathBuf::from(option_value(
                    args,
                    index,
                    "network-run",
                    option,
                )?));
                index += 2;
            }
            "--arg" => {
                arguments.push(option_value(args, index, "network-run", option)?.to_owned());
                index += 2;
            }
            "--stdin" if stdin_path.is_none() => {
                stdin_path = Some(PathBuf::from(option_value(
                    args,
                    index,
                    "network-run",
                    option,
                )?));
                index += 2;
            }
            "--max-steps" if max_steps.is_none() => {
                max_steps = Some(positive_number(
                    "network-run",
                    option,
                    number_option_value(args, index, "network-run", option)?,
                )?);
                index += 2;
            }
            value if value.starts_with('-') => {
                eprintln!("unknown network-run option `{value}` or repeated singleton option");
                return Err(2);
            }
            value if positional.is_none() => {
                positional = Some(PathBuf::from(value));
                index += 1;
            }
            _ => {
                eprintln!("network-run accepts at most one project selector");
                return Err(2);
            }
        }
    }
    if positional.is_some() && manifest.is_some() {
        eprintln!("network-run cannot combine a project path with --manifest-path");
        return Err(2);
    }
    if arguments.len() > 16 {
        eprintln!("network-run accepts at most 16 --arg values");
        return Err(2);
    }
    let fixture_path = fixture.ok_or_else(|| {
        eprintln!("network-run requires --fixture <fixture.json>");
        2
    })?;
    let manifest_path = match (positional, manifest) {
        (None, None) => PathBuf::from(DEFAULT_MANIFEST),
        (None, Some(path)) => normalize_project_path(path),
        (Some(path), None) => resolve_positional(path),
        (Some(_), Some(_)) => unreachable!("ambiguity rejected above"),
    };
    Ok(NetworkRunOptions {
        manifest_path,
        fixture_path,
        arguments,
        stdin_path,
        max_steps,
    })
}

pub(crate) fn parse_run(args: &[String]) -> Result<ExecutionOptions, u8> {
    parse(args, "run", true)
}

pub(crate) fn parse_test(args: &[String]) -> Result<ExecutionOptions, u8> {
    parse(args, "test", false)
}

fn suggest_program_arguments(command: &str, input: Option<&std::path::Path>, manifest: bool) {
    if command == "run"
        && !manifest
        && input.is_some_and(|p| p.extension().is_some_and(|ext| ext == "spx"))
    {
        eprintln!(
            "hint: pass program arguments after `--`, for example `semaprax run app.spx -- --help`"
        );
        eprintln!("the program receives `--help` without the first `--`");
    }
}

fn parse(args: &[String], command: &str, allow_source: bool) -> Result<ExecutionOptions, u8> {
    let mut positional = None::<PathBuf>;
    let mut manifest = None::<PathBuf>;
    let mut json = false;
    let mut summary = false;
    let mut fail_undecided = false;
    let mut coverage = false;
    let mut step_profile = None;
    let mut call_trace = None;
    let mut max_steps = None;
    let mut max_bytes = None;
    let mut native = false;
    let mut wasm = false;
    let mut caps = None;
    let mut policy = None;
    let mut preview = false;
    let mut journal = None;
    let mut deadline_ms = None;
    let mut profile = None::<String>;
    let mut managed = None;
    let mut target = None;
    let mut list = false;
    let mut brief = false;
    let mut lines = false;
    let mut decisions = false;
    let mut cases = Vec::new();
    let mut affected_by: Vec<String> = Vec::new();
    let mut revision = None;
    let mut native_timing = false;
    let mut native_timeout_ms = None;
    let mut native_max_output_bytes = None;
    let mut arguments = Vec::new();
    let mut fixed_clock_ms = None;
    let mut grants = semaprax::source_grants::Grants::default();
    let mut https = HttpsOptions::default();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "--" if allow_source => {
                arguments = args[index + 1..].to_vec();
                break;
            }
            "--fixed-clock-ms" if command == "run" && fixed_clock_ms.is_none() => {
                let value = number_option_value(args, index, command, argument)?;
                let max = semaprax::hosted_interpreter::MAX_CLOCK_MS;
                let Some(ms) = value
                    .parse::<i64>()
                    .ok()
                    .filter(|ms| (0..=max).contains(ms) && ms.to_string() == value)
                else {
                    eprintln!("SPX-E164: --fixed-clock-ms requires a decimal integer in 0..={max}");
                    return Err(2);
                };
                fixed_clock_ms = Some(ms);
                index += 2;
            }
            "--allow-https" if command == "run" && https.hosts.len() < 8 => {
                https
                    .hosts
                    .push(option_value(args, index, command, argument)?.to_owned());
                index += 2;
            }
            "--https-fixture" if command == "run" && https.fixture.is_none() => {
                https.fixture = Some(PathBuf::from(option_value(args, index, command, argument)?));
                index += 2;
            }
            "--allow-read" | "--allow-write" | "--allow-env" if allow_source => {
                let value = option_value(args, index, command, argument)?.to_owned();
                match argument {
                    "--allow-read" => grants.read.push(value),
                    "--allow-write" => grants.write.push(value),
                    _ => grants.env.push(value),
                }
                index += 2;
            }
            #[cfg(not(unix))]
            "--allow-random" if allow_source => {
                eprintln!("--allow-random requires the Unix command grant adapter");
                return Err(2);
            }
            #[cfg(unix)]
            "--allow-random" if allow_source && grants.random.is_none() => {
                grants.random = Some(positive_number(
                    command,
                    argument,
                    number_option_value(args, index, command, argument)?,
                )?);
                index += 2;
            }
            "--json" if !json => {
                json = true;
                index += 1;
            }
            "--json" => {
                eprintln!("{command} option `--json` may not be repeated");
                return Err(2);
            }
            "--manifest-path" if manifest.is_none() => {
                manifest = Some(PathBuf::from(option_value(args, index, command, argument)?));
                index += 2;
            }
            "--manifest-path" => {
                eprintln!("{command} option `--manifest-path` may not be repeated");
                return Err(2);
            }
            "--max-steps" if max_steps.is_none() => {
                max_steps = Some(positive_number(
                    command,
                    argument,
                    number_option_value(args, index, command, argument)?,
                )?);
                index += 2;
            }
            "--max-steps" => {
                eprintln!("{command} option `--max-steps` may not be repeated");
                return Err(2);
            }
            "--max-bytes" if max_bytes.is_none() => {
                max_bytes = Some(positive_number(
                    command,
                    argument,
                    option_value(args, index, command, argument)?,
                )?);
                index += 2;
            }
            "--max-bytes" => {
                eprintln!("{command} option `--max-bytes` may not be repeated");
                return Err(2);
            }
            "--summary" if command == "test" && !summary => {
                summary = true;
                index += 1;
            }
            "--fail-undecided" if command == "test" && !fail_undecided => {
                fail_undecided = true;
                index += 1;
            }
            "--step-profile" if allow_source && step_profile.is_none() => {
                let rows = positive_number(
                    command,
                    argument,
                    number_option_value(args, index, command, argument)?,
                )?;
                if rows > MAX_PROFILE_ROWS {
                    eprintln!(
                        "run option `--step-profile` accepts at most {MAX_PROFILE_ROWS} functions"
                    );
                    return Err(2);
                }
                step_profile = Some(rows);
                index += 2;
            }
            "--call-trace" if allow_source && call_trace.is_none() => {
                let events = positive_number(
                    command,
                    argument,
                    number_option_value(args, index, command, argument)?,
                )?;
                if events > MAX_CALL_EVENTS {
                    eprintln!("run option `--call-trace` accepts at most {MAX_CALL_EVENTS} events");
                    return Err(2);
                }
                call_trace = Some(events);
                index += 2;
            }
            "--coverage" if command == "test" && !coverage => {
                coverage = true;
                index += 1;
            }
            "--brief" if command == "test" && !brief => {
                brief = true;
                index += 1;
            }
            "--decisions" if command == "test" && !decisions => {
                decisions = true;
                index += 1;
            }
            "--lines" if command == "test" && !lines => {
                lines = true;
                index += 1;
            }
            "--list" if command == "test" && !list => {
                list = true;
                index += 1;
            }
            "--case" if command == "test" => {
                let id = option_value(args, index, command, argument)?;
                if cases.len() >= semaprax::project::ProjectRevision::MAX_SELECTED_TESTS
                    || id.is_empty()
                    || id.len() > semaprax::project::MAX_STABLE_ID_BYTES
                    || cases.iter().any(|seen| seen == id)
                {
                    eprintln!("test --case requires at most 64 distinct bounded stable IDs");
                    return Err(2);
                }
                cases.push(id.to_owned());
                index += 2;
            }
            "--affected-by" if command == "test" => {
                let id = option_value(args, index, command, argument)?;
                if affected_by.len() >= semaprax::project::ProjectRevision::MAX_SELECTED_TESTS
                    || id.is_empty()
                    || id.len() > semaprax::project::MAX_STABLE_ID_BYTES
                    || affected_by.iter().any(|seen| seen == id)
                {
                    eprintln!("test --affected-by requires at most 64 distinct bounded stable IDs");
                    return Err(2);
                }
                affected_by.push(id.to_owned());
                index += 2;
            }
            "--if-revision" if command == "test" && revision.is_none() => {
                let value = option_value(args, index, command, argument)?;
                if !value.strip_prefix("sha256:").is_some_and(|hex| {
                    hex.len() == 64
                        && hex
                            .bytes()
                            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                }) {
                    eprintln!("test --if-revision requires a project revision digest");
                    return Err(2);
                }
                revision = Some(value.to_owned());
                index += 2;
            }
            "--target" if command == "test" && target.is_none() => {
                let value = option_value(args, index, command, argument)?;
                if !matches!(
                    value,
                    "native" | "wasm" | "interpreter" | "native-collection-record-pure.v1"
                ) {
                    eprintln!("test option `--target` requires native, wasm or interpreter");
                    return Err(2);
                }
                target = Some(value.to_owned());
                index += 2;
            }
            "--native-timing" if command == "test" && !native_timing => {
                native_timing = true;
                index += 1;
            }
            "--native-timeout-ms" if command == "test" && native_timeout_ms.is_none() => {
                native_timeout_ms = Some(positive_number(
                    command,
                    argument,
                    number_option_value(args, index, command, argument)?,
                )? as u64);
                index += 2;
            }
            "--native-max-output-bytes"
                if command == "test" && native_max_output_bytes.is_none() =>
            {
                native_max_output_bytes = Some(positive_number(
                    command,
                    argument,
                    number_option_value(args, index, command, argument)?,
                )?);
                index += 2;
            }
            "--deadline-ms" if allow_source && deadline_ms.is_none() => {
                let value = positive_number(
                    command,
                    argument,
                    number_option_value(args, index, command, argument)?,
                )?;
                if value > 300_000 {
                    eprintln!("run option `--deadline-ms` requires an integer from 1 to 300000");
                    return Err(2);
                }
                deadline_ms = Some(value as u64);
                index += 2;
            }
            "--caps" if allow_source && caps.is_none() => {
                caps = Some(option_value(args, index, command, argument)?.to_owned());
                index += 2;
            }
            "--policy" if allow_source && policy.is_none() => {
                policy = Some(PathBuf::from(option_value(args, index, command, argument)?));
                index += 2;
            }
            "--policy-preview" if allow_source && !preview => {
                preview = true;
                index += 1;
            }
            "--record" | "--record-denials" if allow_source && journal.is_none() => {
                let path = PathBuf::from(option_value(args, index, command, argument)?);
                journal = Some(CommandJournalFile::Record {
                    path,
                    denials: argument == "--record-denials",
                });
                index += 2;
            }
            "--replay" | "--replay-denials" if allow_source && journal.is_none() => {
                let path = PathBuf::from(option_value(args, index, command, argument)?);
                journal = Some(CommandJournalFile::Replay {
                    path,
                    denials: argument == "--replay-denials",
                });
                index += 2;
            }
            "--wasm" if allow_source && !wasm => {
                wasm = true;
                index += 1;
            }
            "--profile" if allow_source && profile.is_none() => {
                profile = Some(option_value(args, index, command, argument)?.to_owned());
                index += 2;
            }
            "--managed-bytes" if allow_source && managed.is_none() => {
                managed = Some(super::fused_profile::account(option_value(
                    args, index, command, argument,
                )?)?);
                index += 2;
            }
            "--native" if allow_source && !native => {
                native = true;
                index += 1;
            }
            "--native" if allow_source => {
                eprintln!("{command} option `--native` may not be repeated");
                return Err(2);
            }
            option if option.starts_with('-') => {
                eprintln!("unknown {command} option `{option}`");
                suggest_program_arguments(command, positional.as_deref(), manifest.is_some());
                return Err(2);
            }
            path if positional.is_none() => {
                positional = Some(PathBuf::from(path));
                index += 1;
            }
            _ => {
                eprintln!("{command} accepts at most one input selector");
                suggest_program_arguments(command, positional.as_deref(), manifest.is_some());
                return Err(2);
            }
        }
    }
    if positional.is_some() && manifest.is_some() {
        eprintln!("{command} cannot combine an input file with --manifest-path");
        return Err(2);
    }
    let input = match (positional, manifest) {
        (None, None) => ExecutionInput::Project(PathBuf::from(DEFAULT_MANIFEST)),
        (None, Some(path)) => ExecutionInput::Project(normalize_project_path(path)),
        (Some(path), None) => match resolve_positional(path) {
            path if is_project_manifest(&path) => ExecutionInput::Project(path),
            path if allow_source => ExecutionInput::Source(path),
            path if path.extension().is_some_and(|extension| extension == "spx") => {
                ExecutionInput::Source(path)
            }
            path if path.extension().is_none() => ExecutionInput::Project(path),
            _ => {
                eprintln!("{command} requires a Project v1 semaprax.toml manifest");
                return Err(2);
            }
        },
        (Some(_), Some(_)) => unreachable!("ambiguity rejected above"),
    };
    let command_policy = match (policy, caps) {
        (None, None) if !wasm && !preview && journal.is_none() && deadline_ms.is_none() => None,
        (Some(path), Some(caps))
            if matches!(input, ExecutionInput::Source(_))
                && profile.is_none()
                && managed.is_none()
                && max_bytes.is_none()
                && (deadline_ms.is_none() || !(preview || journal.is_some()))
                && !(wasm && (native || json || max_steps.is_some()))
                // A replay takes its arguments and its fuel from the file.
                && match &journal {
                    None => true,
                    Some(CommandJournalFile::Record { .. }) => !(native || wasm || preview),
                    Some(CommandJournalFile::Replay { .. }) => {
                        !(native || wasm || preview || max_steps.is_some())
                            && arguments.is_empty()
                    }
                } =>
        {
            Some(CommandPolicy {
                path,
                caps,
                wasm,
                preview,
                journal,
                deadline_ms,
            })
        }
        _ => {
            eprintln!("policy execution requires run <file> --caps <effects|none> --policy <file> [--policy-preview|--record <new-file>|--record-denials <new-file>|--replay <file>|--replay-denials <file>] [--native|--wasm|[--json] [--max-steps N]]. Recording and replay use the interpreter. Replay takes no arguments or --max-steps");
            return Err(2);
        }
    };
    let (fused_account, partition_account) = match profile.as_deref() {
        Some(semaprax::fused_source::PROFILE)
            if matches!(input, ExecutionInput::Source(_))
                && arguments.is_empty()
                && max_bytes.is_none() =>
        {
            (
                Some(managed.ok_or_else(|| {
                    eprintln!(
                        "fused-construction-v1 requires explicit --managed-bytes <1..=1073741824>"
                    );
                    2
                })?),
                None,
            )
        }
        Some(semaprax::interpreter::partition_source::PROFILE)
            if matches!(input, ExecutionInput::Source(_))
                && arguments.is_empty()
                && max_bytes.is_none()
                && max_steps.is_none()
                && !native =>
        {
            (
                None,
                Some(managed.ok_or_else(|| {
                    eprintln!(
                        "byte-partition-v1 requires explicit --managed-bytes <1..=1073741824>"
                    );
                    2
                })?),
            )
        }
        Some(semaprax::interpreter::partition_source::PROFILE) => {
            eprintln!("byte-partition-v1 requires one source file and accepts only --managed-bytes and --json");
            return Err(2);
        }
        Some(_) => {
            eprintln!("run profile requires fused-construction-v1, one source file, no arguments and no --max-bytes");
            return Err(2);
        }
        None if managed.is_some() => {
            eprintln!(
                "--managed-bytes requires --profile fused-construction-v1 or byte-partition-v1"
            );
            return Err(2);
        }
        None => (None, None),
    };
    if native && ((json && fused_account.is_none()) || max_steps.is_some() || max_bytes.is_some()) {
        eprintln!(
            "native run cannot combine `--native` with interpreter output or capacity options"
        );
        return Err(2);
    }
    let native_test = if matches!(
        target.as_deref(),
        Some("native" | "wasm" | "native-collection-record-pure.v1")
    ) {
        if max_steps.is_some() || max_bytes.is_some() {
            eprintln!("native test cannot use interpreter --max-steps or --max-bytes");
            return Err(2);
        }
        if native_timing && target.as_deref() != Some("native") {
            eprintln!("only `--target native` admits diagnostic timing");
            return Err(2);
        }
        if native_timing && !json {
            eprintln!("native diagnostic timing requires `--json`");
            return Err(2);
        }
        let timeout_ms = native_timeout_ms.unwrap_or(10_000);
        let max_output_bytes = native_max_output_bytes.unwrap_or(65_536);
        if timeout_ms > 600_000 || max_output_bytes > 1_048_576 {
            eprintln!("native test limits exceed 600000 ms or 1048576 output bytes");
            return Err(2);
        }
        Some(NativeTestLimits {
            wasm: target.as_deref() == Some("wasm"),
            collection_record_pure: target.as_deref() == Some("native-collection-record-pure.v1"),
            diagnostic_timing: native_timing,
            timeout_ms,
            max_output_bytes,
        })
    } else {
        if native_timing || native_timeout_ms.is_some() || native_max_output_bytes.is_some() {
            eprintln!("native test limits require `--target native`");
            return Err(2);
        }
        None
    };
    if summary
        && (json
            || lines
            || brief
            || list
            || native_test.is_some()
            || (revision.is_some() && cases.is_empty() && affected_by.is_empty()))
    {
        eprintln!("test --summary requires interpreter execution and cannot combine with list, json, brief or lines");
        return Err(2);
    }
    if step_profile.is_some() && (native || command_policy.is_some() || profile.is_some()) {
        eprintln!("run --step-profile counts ordinary interpreter steps; it cannot combine with --native, --caps or --profile");
        return Err(2);
    }
    if call_trace.is_some()
        && (!matches!(input, ExecutionInput::Source(_))
            || native
            || command_policy.is_some()
            || profile.is_some()
            || step_profile.is_some())
    {
        eprintln!("run --call-trace records the interpreter calls of one source file; it cannot combine with a project, --native, --caps, --policy, --profile or --step-profile");
        return Err(2);
    }
    if coverage
        && (json
            || lines
            || brief
            || list
            || !cases.is_empty()
            || !affected_by.is_empty()
            || revision.is_some()
            || native_test.is_some())
    {
        eprintln!("test --coverage runs the whole interpreted suite and prints text; it combines only with --summary, --max-steps and --max-bytes");
        return Err(2);
    }
    if decisions
        && (json
            || lines
            || list
            || brief
            || summary
            || (cases.is_empty() && affected_by.is_empty()))
    {
        eprintln!("test --decisions requires --case or --affected-by and no other report mode");
        return Err(2);
    }
    let test_selection = if !affected_by.is_empty() {
        if list || !cases.is_empty() || brief || lines || native_test.is_some() {
            eprintln!("test --affected-by combines only with --summary, --decisions or --json, --if-revision, --max-steps and --max-bytes, without a native target");
            return Err(2);
        }
        Some(TestSelection {
            affected_by,
            cases,
            revision,
            brief,
            lines: !summary && !json,
            decisions,
        })
    } else if list || !cases.is_empty() || revision.is_some() || brief || lines {
        if (!summary && !decisions && json == lines)
            || (lines && brief)
            || list != cases.is_empty()
            || native_test.is_some()
        {
            eprintln!("test selection requires --list or --case with --json or --lines, or --case with --summary, without a native target");
            return Err(2);
        }
        Some(TestSelection {
            affected_by,
            cases,
            revision,
            brief,
            lines: lines || decisions,
            decisions,
        })
    } else {
        None
    };
    if command == "test"
        && matches!(input, ExecutionInput::Source(_))
        && (test_selection.as_ref().is_some_and(|s| {
            s.cases.is_empty() || s.lines || s.brief || s.decisions || s.revision.is_some()
        }) || coverage
            || max_bytes.is_some()
            || native_test.is_some_and(|limits| limits.collection_record_pure))
    {
        eprintln!("test <file.spx> accepts --json, --summary, --max-steps, --case with --json or --summary, or --target native or wasm with its limits");
        return Err(2);
    }
    if fail_undecided && (native_test.is_some() || test_selection.is_some() || coverage) {
        eprintln!("test --fail-undecided judges the laws of a whole suite on the interpreter; it does not combine with --target, --list, --case, --affected-by or --coverage");
        return Err(2);
    }
    if !grants.is_empty() && command != "run" {
        eprintln!("`--allow-read`, `--allow-write`, `--allow-env` and `--allow-random` belong to `run`; a test declares its inputs");
        return Err(2);
    }
    if !grants.is_empty() && (command_policy.is_some() || profile.is_some()) {
        eprintln!("`--allow-read`, `--allow-write`, `--allow-env` and `--allow-random` grant a plain `run`; they do not combine with --caps, --policy or --profile");
        return Err(2);
    }
    if fixed_clock_ms.is_some()
        && (native || command_policy.is_some() || profile.is_some() || !https.hosts.is_empty())
    {
        eprintln!("SPX-E164: --fixed-clock-ms requires a plain interpreter run without HTTPS");
        return Err(2);
    }
    if (!https.hosts.is_empty() || https.fixture.is_some())
        && (https.hosts.is_empty()
            || !matches!(input, ExecutionInput::Source(_))
            || command_policy.is_some()
            || profile.is_some()
            || !arguments.is_empty()
            || !grants.is_empty())
    {
        eprintln!("use run <file> --allow-https HOST[:PORT] [--https-fixture FILE] without other grants, profiles or program arguments");
        return Err(2);
    }
    Ok(ExecutionOptions {
        command_policy,
        test_selection,
        input,
        json,
        summary,
        fail_undecided,
        coverage,
        step_profile,
        call_trace,
        max_steps,
        max_bytes,
        native,
        fused_account,
        partition_account,
        native_test,
        arguments,
        grants,
        fixed_clock_ms,
        https,
    })
}

fn option_value<'a>(
    args: &'a [String],
    index: usize,
    command: &str,
    option: &str,
) -> Result<&'a str, u8> {
    args.get(index + 1)
        .filter(|value| !value.starts_with('-'))
        .map(String::as_str)
        .ok_or_else(|| {
            eprintln!("{command} option `{option}` requires a value");
            2
        })
}

fn positive_number(command: &str, option: &str, value: &str) -> Result<usize, u8> {
    if value.is_empty()
        || value == "0"
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        eprintln!("{command} option `{option}` requires a canonical positive integer");
        return Err(2);
    }
    let parsed = value.parse::<usize>().map_err(|_| {
        eprintln!("{command} option `{option}` requires a canonical positive integer");
        2
    })?;
    if option == "--max-steps" && parsed > semaprax::interpreter::MAX_STEPS_LIMIT {
        eprintln!(
            "{command} option `--max-steps` requires an integer between 1 and {}",
            semaprax::interpreter::MAX_STEPS_LIMIT
        );
        return Err(2);
    }
    Ok(parsed)
}

fn number_option_value<'a>(
    args: &'a [String],
    index: usize,
    command: &str,
    option: &str,
) -> Result<&'a str, u8> {
    args.get(index + 1).map(String::as_str).ok_or_else(|| {
        eprintln!("{command} option `{option}` requires a value");
        2
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn run_preserves_legacy_source_and_selects_projects_explicitly() {
        assert_eq!(
            parse_run(&strings(&["legacy.spx"])).unwrap(),
            ExecutionOptions {
                command_policy: None,
                input: ExecutionInput::Source(PathBuf::from("legacy.spx")),
                json: false,
                summary: false,
                fail_undecided: false,
                coverage: false,
                step_profile: None,
                call_trace: None,
                max_steps: None,
                max_bytes: None,
                native: false,
                fused_account: None,
                partition_account: None,
                native_test: None,
                test_selection: None,
                arguments: Vec::new(),
                grants: Default::default(),
                fixed_clock_ms: None,
                https: Default::default(),
            }
        );
        assert_eq!(
            parse_run(&[]).unwrap(),
            ExecutionOptions {
                command_policy: None,
                input: ExecutionInput::Project(PathBuf::from(DEFAULT_MANIFEST)),
                json: false,
                summary: false,
                fail_undecided: false,
                coverage: false,
                step_profile: None,
                call_trace: None,
                max_steps: None,
                max_bytes: None,
                native: false,
                fused_account: None,
                partition_account: None,
                native_test: None,
                test_selection: None,
                arguments: Vec::new(),
                grants: Default::default(),
                fixed_clock_ms: None,
                https: Default::default(),
            }
        );
        assert_eq!(
            parse_run(&strings(&[
                "--manifest-path",
                "fixtures/semaprax.toml",
                "--json",
                "--max-steps",
                "4096",
                "--max-bytes",
                "65536",
            ]))
            .unwrap(),
            ExecutionOptions {
                command_policy: None,
                input: ExecutionInput::Project(normalize_project_path(PathBuf::from(
                    "fixtures/semaprax.toml",
                ))),
                json: true,
                summary: false,
                fail_undecided: false,
                coverage: false,
                step_profile: None,
                call_trace: None,
                max_steps: Some(4096),
                max_bytes: Some(65536),
                native: false,
                fused_account: None,
                partition_account: None,
                native_test: None,
                test_selection: None,
                arguments: Vec::new(),
                grants: Default::default(),
                fixed_clock_ms: None,
                https: Default::default(),
            }
        );
        assert_eq!(
            parse_run(&strings(&[
                "legacy.spx",
                "--json",
                "--max-steps",
                "4096",
                "--max-bytes",
                "65536",
            ]))
            .unwrap(),
            ExecutionOptions {
                command_policy: None,
                input: ExecutionInput::Source(PathBuf::from("legacy.spx")),
                json: true,
                summary: false,
                fail_undecided: false,
                coverage: false,
                step_profile: None,
                call_trace: None,
                max_steps: Some(4096),
                max_bytes: Some(65536),
                native: false,
                fused_account: None,
                partition_account: None,
                native_test: None,
                test_selection: None,
                arguments: Vec::new(),
                grants: Default::default(),
                fixed_clock_ms: None,
                https: Default::default(),
            }
        );
        assert!(parse_run(&strings(&["legacy.spx", "--native", "--json"])).is_err());
    }

    #[test]
    fn run_passes_arguments_after_the_separator_to_a_source_file() {
        let options = parse_run(&strings(&[
            "loglens.spx",
            "--native",
            "--",
            "sample.log",
            "--top",
            "3",
        ]))
        .unwrap();
        assert!(options.native);
        assert_eq!(options.arguments, strings(&["sample.log", "--top", "3"]));
        assert!(parse_run(&strings(&["loglens.spx", "--"]))
            .unwrap()
            .arguments
            .is_empty());
        let default_run = parse_run(&strings(&["--", "sample.log"])).unwrap();
        assert_eq!(
            default_run.input,
            ExecutionInput::Project(PathBuf::from(DEFAULT_MANIFEST))
        );
        assert_eq!(default_run.arguments, strings(&["sample.log"]));
        assert!(parse_test(&strings(&["--", "sample.log"])).is_err());
    }

    #[test]
    fn test_accepts_only_default_or_explicit_project_manifests() {
        assert_eq!(
            parse_test(&strings(&["fixtures/semaprax.toml", "--max-steps", "1",])).unwrap(),
            ExecutionOptions {
                command_policy: None,
                input: ExecutionInput::Project(normalize_project_path(PathBuf::from(
                    "fixtures/semaprax.toml",
                ))),
                json: false,
                summary: false,
                fail_undecided: false,
                coverage: false,
                step_profile: None,
                call_trace: None,
                max_steps: Some(1),
                native: false,
                fused_account: None,
                partition_account: None,
                native_test: None,
                test_selection: None,
                max_bytes: None,
                arguments: Vec::new(),
                grants: Default::default(),
                fixed_clock_ms: None,
                https: Default::default(),
            }
        );
        assert_eq!(
            parse_test(&strings(&["legacy.spx"])).unwrap().input,
            ExecutionInput::Source(PathBuf::from("legacy.spx"))
        );
        assert!(parse_test(&strings(&["legacy.txt"])).is_err());
        assert!(parse_test(&strings(&["legacy.spx", "--coverage"])).is_err());
        assert_eq!(
            parse_test(&strings(&["missing-project"])).unwrap().input,
            ExecutionInput::Project(PathBuf::from("missing-project"))
        );
        let directory = std::env::temp_dir().join(format!(
            "semaprax-test-directory-operand-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let operand = directory.to_string_lossy().into_owned();
        let expected = ExecutionInput::Project(directory.join(DEFAULT_MANIFEST));
        assert_eq!(
            parse_test(std::slice::from_ref(&operand)).unwrap().input,
            expected
        );
        assert_eq!(parse_run(&[operand]).unwrap().input, expected);
        std::fs::remove_dir(&directory).unwrap();
        assert!(parse_test(&strings(&["--max-bytes", "0"])).is_err());
        assert!(parse_test(&strings(&["--max-steps", "01"])).is_err());
        assert!(parse_test(&strings(&["--max-steps", "-1"])).is_err());
        let max_steps = semaprax::interpreter::MAX_STEPS_LIMIT;
        assert_eq!(
            parse_test(&["--max-steps".into(), max_steps.to_string()])
                .unwrap()
                .max_steps,
            Some(max_steps)
        );
        assert!(parse_test(&["--max-steps".into(), (max_steps + 1).to_string()]).is_err());
        assert!(parse_test(&strings(&[
            DEFAULT_MANIFEST,
            "--manifest-path",
            "fixtures/semaprax.toml",
        ]))
        .is_err());
    }

    #[test]
    fn native_test_selection_has_bounded_host_limits_and_no_interpreter_fuel() {
        let options = parse_test(&strings(&[
            "--target",
            "native",
            "--native-timeout-ms",
            "25",
            "--native-max-output-bytes",
            "1024",
        ]))
        .unwrap();
        assert_eq!(
            options.native_test,
            Some(NativeTestLimits {
                wasm: false,
                collection_record_pure: false,
                diagnostic_timing: false,
                timeout_ms: 25,
                max_output_bytes: 1024,
            })
        );
        assert_eq!(
            parse_test(&strings(&["--target", "native"]))
                .unwrap()
                .native_test,
            Some(NativeTestLimits {
                wasm: false,
                collection_record_pure: false,
                diagnostic_timing: false,
                timeout_ms: 10_000,
                max_output_bytes: 65_536
            })
        );
        for arguments in [
            &["--target", "native", "--max-steps", "10"][..],
            &["--target", "native", "--max-bytes", "10"][..],
            &["--native-timeout-ms", "10"][..],
            &["--target", "native", "--target", "native"][..],
            &["--target", "web"][..],
            &["--target", "native", "--native-timeout-ms", "0"][..],
            &["--target", "native", "--native-timeout-ms", "600001"][..],
            &["--target", "native", "--native-max-output-bytes", "1048577"][..],
        ] {
            assert!(parse_test(&strings(arguments)).is_err());
        }
        assert!(parse_run(&strings(&["--target", "native"])).is_err());
    }
    #[test]
    fn native_diagnostic_timing_requires_explicit_native_json_selection() {
        let options = parse_test(&strings(&[
            "--target",
            "native",
            "--json",
            "--native-timing",
            "--native-timeout-ms",
            "100",
        ]))
        .unwrap();
        let limits = options.native_test.unwrap();
        assert!(limits.diagnostic_timing);
        assert_eq!(limits.timeout_ms, 100);
        for arguments in [
            &["--native-timing", "--json"][..],
            &["--target", "native", "--native-timing"][..],
            &["--target", "interpreter", "--json", "--native-timing"][..],
            &[
                "--target",
                "native",
                "--json",
                "--native-timing",
                "--native-timing",
            ][..],
        ] {
            assert!(parse_test(&strings(arguments)).is_err());
        }
        assert!(parse_run(&strings(&["--json", "--native-timing"])).is_err());
    }
    #[test]
    fn collection_record_native_test_successor_requires_explicit_closed_selection() {
        let selected = parse_test(&strings(&[
            ".",
            "--target",
            "native-collection-record-pure.v1",
            "--json",
        ]))
        .unwrap();
        assert!(selected.native_test.unwrap().collection_record_pure);
        assert!(
            !parse_test(&strings(&[".", "--target", "native"]))
                .unwrap()
                .native_test
                .unwrap()
                .collection_record_pure
        );
        for arguments in [
            &["--target", "native-collection-record-pure.v2"][..],
            &[
                "--target",
                "native-collection-record-pure.v1",
                "--json",
                "--native-timing",
            ][..],
            &[
                "--target",
                "native-collection-record-pure.v1",
                "--max-steps",
                "10",
            ][..],
            &[
                "--target",
                "native-collection-record-pure.v1",
                "--max-bytes",
                "10",
            ][..],
            &[
                "--target",
                "native-collection-record-pure.v1",
                "--target",
                "native",
            ][..],
        ] {
            assert!(parse_test(&strings(arguments)).is_err());
        }
    }

    #[test]
    fn coverage_is_a_whole_suite_text_report() {
        let options = parse_test(&strings(&[
            ".",
            "--coverage",
            "--summary",
            "--max-bytes",
            "9",
        ]))
        .unwrap();
        assert!(options.coverage && options.summary);
        for other in [
            &["--json"][..],
            &["--coverage"][..],
            &["--list", "--lines"][..],
            &["--case", "a.b", "--lines"][..],
            &["--target", "native"][..],
        ] {
            let args = [&[".", "--coverage"][..], other].concat();
            assert!(parse_test(&strings(&args)).is_err(), "{other:?}");
        }
        assert!(parse_run(&strings(&["a.spx", "--coverage"])).is_err());
    }

    #[test]
    fn flags_that_grant_belong_to_a_plain_run() {
        let granted = parse_run(&strings(&["f.spx", "--allow-env", "HOME", "--", "x"])).unwrap();
        assert_eq!(granted.grants.env, ["HOME"]);
        assert_eq!(granted.arguments, ["x"]);
        let policy = "f.spx --allow-write out --caps none --policy p.json";
        for refused in [
            policy,
            "f.spx --allow-read in --profile fused-construction-v1",
            "f.spx --allow-env HOME --profile byte-partition-v1",
        ] {
            let words: Vec<&str> = refused.split(' ').collect();
            assert_eq!(parse_run(&strings(&words)).unwrap_err(), 2, "{refused}");
        }
        // Whether the Project is such a program shows only when it is linked.
        let project = parse_run(&strings(&[
            "--manifest-path",
            "semaprax.toml",
            "--native",
            "--allow-env",
            "HOME",
            "--",
            "x",
        ]))
        .unwrap();
        assert!(project.native);
        assert_eq!(project.grants.env, ["HOME"]);
        assert_eq!(project.arguments, ["x"]);
        assert_eq!(
            parse_test(&strings(&["--allow-env", "HOME"])).unwrap_err(),
            2
        );
    }

    #[test]
    fn step_profile_selects_ordinary_interpretation() {
        let options = parse_run(&strings(&["a.spx", "--step-profile", "5", "--json"])).unwrap();
        assert_eq!(options.step_profile, Some(5));
        for refused in [
            &["a.spx", "--step-profile"][..],
            &["a.spx", "--step-profile", "0"][..],
            &["a.spx", "--step-profile", "1001"][..],
            &["a.spx", "--step-profile", "5", "--native"][..],
        ] {
            assert!(parse_run(&strings(refused)).is_err(), "{refused:?}");
        }
        assert!(parse_test(&strings(&["--step-profile", "5"])).is_err());
    }

    #[test]
    fn call_trace_selects_an_ordinary_interpreted_source_file() {
        let options = parse_run(&strings(&["a.spx", "--call-trace", "4096", "--json"])).unwrap();
        assert_eq!(options.call_trace, Some(4096));
        for refused in [
            "a.spx --call-trace",
            "a.spx --call-trace 0",
            "a.spx --call-trace 4097",
            "a.spx --call-trace 5 --call-trace 5",
            "a.spx --call-trace 5 --native",
            "a.spx --call-trace 5 --step-profile 5",
            "a.spx --call-trace 5 --caps none --policy p.json",
            "a.spx --call-trace 5 --profile fused-construction-v1 --managed-bytes 9",
            "a.spx --call-trace 5 --profile byte-partition-v1 --managed-bytes 9",
            "--call-trace 5",
            "--manifest-path semaprax.toml --call-trace 5",
        ] {
            let words: Vec<&str> = refused.split(' ').collect();
            assert_eq!(parse_run(&strings(&words)).unwrap_err(), 2, "{refused}");
        }
        assert!(parse_test(&strings(&["a.spx", "--call-trace", "5"])).is_err());
    }
}
