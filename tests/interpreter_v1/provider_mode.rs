//! Deterministic-provider requirements of the hosted interpreter: a marked
//! module runs on a fixture, and refuses any other provider with `SPX-E164`
//! before a single provider hook runs. No test here reaches a host resource.

use std::cell::Cell;
use std::path::Path;

use semaprax::filesystem_provider::{
    FileFailure, FileOperation, FileProvider, FixtureFileProvider, OperationLimit,
    ReadOnlyFileProvider,
};
use semaprax::hosted_interpreter::{
    execute_filesystem_command, execute_network_command, HostedCommandInput,
};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::network_provider::{
    Deadline, DeniedNetworkProvider, FixtureNetworkProvider, HttpFailure, NetworkFailure,
    NetworkProvider, ProviderConnection, WaitState,
};
use semaprax::{hir, parse, verify};

const STEPS: usize = 100_000;

/// A restricted helper beside an unrestricted one, both reading `a`.
const FILES: &str = r#"
module mode.files;

permit { fs.isolated, fs.read }

@id("mode.restricted")
fn restricted() -> usize
    uses { fs.isolated, fs.read }
{
    let path = [97u8];
    let data = file_read(array_as_slice(path), 1usize, 8usize);
    byte_len(bytes_as_slice(data))
}

@id("mode.plain")
fn plain() -> usize
    uses { fs.read }
{
    let path = [97u8];
    let data = file_read(array_as_slice(path), 1usize, 8usize);
    byte_len(bytes_as_slice(data))
}

@id("mode.run")
fn run() -> bool
    uses { fs.isolated, fs.read }
{
    let first = restricted();
    let second = plain();
    first == 2usize && second == 2usize
}

@id("main")
fn main() -> i64 { 0 }
"#;

/// The same shape over HTTPS; `URL` is the byte array of [`URL`].
const HTTPS: &str = r#"
module mode.https;

permit { network.http, network.http.recorded }

@id("mode.restricted")
fn restricted() -> usize
    uses { network.http, network.http.recorded }
{
    let url = URL;
    let response = https_get(array_as_slice(url), 1024usize);
    byte_len(bytes_as_slice(response))
}

@id("mode.plain")
fn plain() -> usize
    uses { network.http }
{
    let url = URL;
    let response = https_get(array_as_slice(url), 1024usize);
    byte_len(bytes_as_slice(response))
}

@id("mode.run")
fn run() -> bool
    uses { network.http, network.http.recorded }
{
    let first = restricted();
    let second = plain();
    first == 46usize && second == 46usize
}

@id("main")
fn main() -> i64 { 0 }
"#;

const URL: &str = "https://example.test/data";
const RESPONSE: &str = "HTTP/1.1 200 semaprax\r\ncontent-length: 2\r\n\r\nok";

fn https_source() -> String {
    let bytes: Vec<String> = URL.bytes().map(|byte| format!("{byte}u8")).collect();
    HTTPS.replace("URL", &format!("[{}]", bytes.join(", ")))
}

fn without_file_marker() -> String {
    FILES.replace("fs.isolated, ", "")
}

fn codes(source: &str) -> Vec<&'static str> {
    let ast = parse(source, Path::new("provider-mode.spx")).unwrap();
    verify::verify(&ast).iter().map(|row| row.code).collect()
}

fn resolved(source: &str) -> hir::ResolvedProgram {
    let ast = parse(source, Path::new("provider-mode.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}\n{source}");
    hir::resolve(&ast).unwrap()
}

fn run_files(source: &str, provider: &mut dyn FileProvider) -> CommandEvaluationOutcome {
    execute_filesystem_command(&resolved(source), "mode.run", provider, STEPS)
        .unwrap()
        .outcome
}

fn run_https(source: &str, provider: &mut dyn NetworkProvider) -> CommandEvaluationOutcome {
    let input = HostedCommandInput::default();
    execute_network_command(&resolved(source), "mode.run", &input, provider, STEPS)
        .unwrap()
        .evaluation
        .outcome
}

fn refuse_files(provider: &mut dyn FileProvider) {
    let error = execute_filesystem_command(&resolved(FILES), "mode.run", provider, STEPS)
        .expect_err("a provider that is no isolated fixture must be refused");
    assert_eq!(error.code, "SPX-E164");
    assert!(error.message.contains("`fs.isolated`"), "{error:?}");
}

fn refuse_https(provider: &mut dyn NetworkProvider) {
    let input = HostedCommandInput::default();
    let program = resolved(&https_source());
    let error = execute_network_command(&program, "mode.run", &input, provider, STEPS)
        .expect_err("a provider that is no recorded fixture must be refused");
    assert_eq!(error.code, "SPX-E164");
    assert!(
        error.message.contains("`network.http.recorded`"),
        "{error:?}"
    );
}

/// Stands in for a live provider: it would answer every request, does not claim
/// to be a fixture, and counts each hook, settlement included.
#[derive(Default)]
struct LiveProbe {
    hooks: Cell<usize>,
    requests: usize,
}

impl LiveProbe {
    fn hook(&self) {
        self.hooks.set(self.hooks.get() + 1);
    }
}

impl FileProvider for LiveProbe {
    fn attempt(&mut self, _: FileOperation) {
        self.hook();
    }
    fn operation_limit(&self) -> OperationLimit {
        self.hook();
        FixtureFileProvider::new([], false)
            .unwrap()
            .operation_limit()
    }
    fn read(&mut self, _: &[u8], _: usize) -> Result<Vec<u8>, FileFailure> {
        self.hook();
        self.requests += 1;
        Ok(b"hi".to_vec())
    }
    fn write_new(&mut self, _: &[u8], _: &[u8]) -> Result<usize, FileFailure> {
        self.hook();
        Err(FileFailure::AuthorityDenied)
    }
    fn settle(&mut self) {
        self.hook();
    }
}

impl NetworkProvider for LiveProbe {
    fn start_invocation(&mut self) -> Option<Deadline> {
        self.hook();
        None
    }
    fn https_get(&mut self, _: &str, _: usize) -> Result<Vec<u8>, HttpFailure> {
        self.hook();
        self.requests += 1;
        Ok(RESPONSE.as_bytes().to_vec())
    }
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        self.hook();
        Err(NetworkFailure::AuthorityDenied)
    }
    fn send(&mut self, _: ProviderConnection, _: &[u8]) -> Result<usize, NetworkFailure> {
        self.hook();
        Err(NetworkFailure::AuthorityDenied)
    }
    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        self.hook();
        Err(NetworkFailure::AuthorityDenied)
    }
    fn wait(&mut self, _: ProviderConnection, _: u32) -> Result<WaitState, NetworkFailure> {
        self.hook();
        Err(NetworkFailure::AuthorityDenied)
    }
    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        self.hook();
        Err(NetworkFailure::AuthorityDenied)
    }
    fn settle(&mut self) {
        self.hook();
    }
}

fn file_fixture(path: &[u8]) -> FixtureFileProvider {
    FixtureFileProvider::new([(path.to_vec(), b"hi".to_vec())], false).unwrap()
}

fn https_fixture(exchanges: usize) -> FixtureNetworkProvider {
    let exchange = serde_json::json!({ "url": URL, "response": RESPONSE });
    let document = serde_json::json!({
        "schema": "semaprax.network-fixture.v3",
        "connections": [],
        "https": vec![exchange; exchanges],
    });
    FixtureNetworkProvider::from_json(&document.to_string()).unwrap()
}

#[test]
fn isolated_files_run_on_a_fixture_and_on_a_view_of_one() {
    let mut fixture = file_fixture(b"a");
    assert_eq!(
        run_files(FILES, &mut fixture),
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    assert_eq!(fixture.settlements(), 1);
    assert_eq!(
        run_files(FILES, &mut ReadOnlyFileProvider::new(&mut fixture)),
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    assert_eq!(fixture.settlements(), 2);
}

#[test]
fn isolated_files_refuse_a_live_provider_before_any_hook() {
    let mut live = LiveProbe::default();
    refuse_files(&mut live);
    refuse_files(&mut ReadOnlyFileProvider::new(&mut live));
    assert_eq!((live.hooks.get(), live.requests), (0, 0));

    // The same provider serves the same program without the marker, so the
    // zero above is the refusal and not a probe that is never called.
    assert_eq!(
        run_files(&without_file_marker(), &mut live),
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    assert_eq!(live.requests, 2);
    assert!(live.hooks.get() > live.requests);
}

#[test]
fn a_file_missing_from_the_fixture_is_a_language_failure() {
    let mut fixture = file_fixture(b"other");
    let CommandEvaluationOutcome::LanguageFailure(status) = run_files(FILES, &mut fixture) else {
        panic!("a missing fixture file must fail");
    };
    assert_eq!(
        (status.domain_id(), status.code()),
        (
            "semaprax.filesystem.v1",
            FileFailure::NotFound.status_code()
        )
    );
    assert_eq!(fixture.settlements(), 1);
}

#[test]
fn recorded_https_replays_its_exchanges_and_fails_when_they_run_out() {
    let source = https_source();
    assert_eq!(
        run_https(&source, &mut https_fixture(2)),
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    for exchanges in [0, 1] {
        let outcome = run_https(&source, &mut https_fixture(exchanges));
        assert!(
            matches!(outcome, CommandEvaluationOutcome::LanguageFailure(_)),
            "{exchanges}: {outcome:?}"
        );
    }
}

#[test]
fn recorded_https_refuses_a_live_provider_before_any_hook() {
    let mut live = LiveProbe::default();
    refuse_https(&mut live);
    refuse_https(&mut DeniedNetworkProvider);
    assert_eq!((live.hooks.get(), live.requests), (0, 0));

    let unmarked = https_source().replace(", network.http.recorded", "");
    assert_eq!(
        run_https(&unmarked, &mut live),
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    assert_eq!(live.requests, 2);
    assert!(live.hooks.get() > live.requests);
}

#[test]
fn a_caller_cannot_drop_the_marker_of_its_helper() {
    let (helpers, entry) = FILES.split_once("@id(\"mode.run\")").unwrap();
    let dropped = format!(
        "{helpers}@id(\"mode.run\"){}",
        entry.replace("fs.isolated, ", "")
    );
    assert!(codes(&dropped).contains(&"SPX-E102"), "{dropped}");

    let unpermitted = FILES.replace("permit { fs.isolated, fs.read }", "permit { fs.read }");
    assert!(codes(&unpermitted).contains(&"SPX-E101"), "{unpermitted}");
}
