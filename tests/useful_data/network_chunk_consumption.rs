//! Incremental consumption of network chunks in an application loop (#3849).
//!
//! A helper owns each `net_recv` chunk in its own frame and returns only Copy
//! parser state, so the loop repeats the receive without a cleanup edge. The
//! fixture and TCP providers, native C11 and the Wasm facade run one program.
//! One deadline covers the whole invocation on every lane; its cases run on
//! virtual or scripted time and never wait it out.

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use semaprax::hosted_interpreter::{
    execute_network_command, HostedCommandInput, HostedCommandResult,
};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::network_provider::{
    DeadlinePolicy, FixtureNetworkProvider, MonotonicClock, NetworkFailure, NetworkProvider,
    ProviderConnection, ScriptedClock, TcpNetworkProvider, WaitState,
};
use semaprax::{format, graph, hir, parse, verify};

const ENTRY: &str = "chunks.run";
/// Four bytes: a three-byte read splits both the `é` and the frame.
const MESSAGE: &str = "n\u{e9}\n";
const MESSAGES: usize = 40;

/// Counts newline-terminated messages and checks UTF-8 sequence lengths.
/// State 0 is open, 1 is end of stream and 2 is malformed.
const PARSER: &str = r#"
module test.network_chunks;

permit { network.connect, network.read, process.stdout.write }

@id("chunks.feed")
record Feed {
    @id("chunks.feed.pending")
    pending: usize,
    @id("chunks.feed.open")
    open: usize,
    @id("chunks.feed.messages")
    messages: usize,
    @id("chunks.feed.state")
    state: usize,
}

@id("chunks.advance")
fn advance(feed: Feed, byte: u8) -> Feed
{
    if feed.pending > 0usize {
        if byte >= 128u8 && byte < 192u8 {
            feed with { pending: feed.pending - 1usize, open: feed.open + 1usize }
        } else {
            feed with { state: 2usize }
        }
    } else {
        if byte == 10u8 {
            feed with { messages: feed.messages + 1usize, open: 0usize }
        } else {
            if byte < 128u8 {
                feed with { open: feed.open + 1usize }
            } else {
                if byte >= 194u8 && byte < 224u8 {
                    feed with { pending: 1usize, open: feed.open + 1usize }
                } else {
                    feed with { state: 2usize }
                }
            }
        }
    }
}

@id("chunks.consume")
fn consume(handle: usize, feed: Feed) -> Feed
    uses { network.read }
{
    let chunk = net_recv(handle, 3usize);
    let view = bytes_as_slice(chunk);
    let size = byte_len(view);
    if size == 0usize {
        return feed with { state: 1usize };
    }
    let mut next = feed;
    let mut index = 0usize;
    while index < size && next.state == 0usize {
        let byte = match byte_get(view, index) { Option::Some { value: item } => item, Option::None {} => 0u8, };
        next = advance(next, byte);
        index = index + 1usize;
        0
    }
    next
}

@id("chunks.run")
fn run() -> bool
    uses { network.connect, network.read, process.stdout.write }
{
    let host = [49u8, 50u8, 55u8, 46u8, 48u8, 46u8, 48u8, 46u8, 49u8];
    let handle = net_connect(array_as_slice(host), __PORT__usize);
    let mut feed = Feed { pending: 0usize, open: 0usize, messages: 0usize, state: 0usize };
    let mut passes = 0usize;
    while feed.state == 0usize && passes < __PASSES__usize {
        passes = passes + 1usize;
        let ready = net_wait(handle, 2000usize);
        feed = if ready == 0usize { feed } else { consume(handle, feed) };
        0
    }
    let closed = net_close(handle);
    let done = [111u8, 107u8];
    if closed == 0usize && feed.state == 1usize && feed.pending == 0usize && feed.open == 0usize && feed.messages == 40usize {
        stdout_append(array_as_slice(done)) == 2usize
    } else {
        false
    }
}

@id("main")
fn main() -> i64 { 0 }
"#;

/// Counts bytes only, so a whole transfer budget stays cheap to interpret.
const DRAIN: &str = r#"
module test.network_drain;

permit { network.connect, network.read, process.stdout.write }

@id("chunks.size")
fn size(handle: usize) -> usize
    uses { network.read }
{
    let chunk = net_recv(handle, 65536usize);
    let view = bytes_as_slice(chunk);
    byte_len(view)
}

@id("chunks.run")
fn run() -> bool
    uses { network.connect, network.read, process.stdout.write }
{
    let host = [49u8, 50u8, 55u8, 46u8, 48u8, 46u8, 48u8, 46u8, 49u8];
    let marker = [111u8, 107u8];
    let staged = stdout_append(array_as_slice(marker));
    let handle = net_connect(array_as_slice(host), __PORT__usize);
    let mut total = 0usize;
    let mut last = 1usize;
    while last > 0usize {
        last = size(handle);
        total = total + last;
        0
    }
    net_close(handle) == 0usize && staged == 2usize && total > 0usize
}

@id("main")
fn main() -> i64 { 0 }
"#;

/// Two waits that each time out after ten seconds. The output staged between
/// them must disappear when the deadline ends the second one, and settlement
/// must release the connection left open.
const WAITS: &str = r#"
module test.network_waits;

permit { network.connect, network.read, process.stdout.write }

@id("chunks.run")
fn run() -> bool
    uses { network.connect, network.read, process.stdout.write }
{
    let host = [49u8, 50u8, 55u8, 46u8, 48u8, 46u8, 48u8, 46u8, 49u8];
    let view = array_as_slice(host);
    let first = net_connect(view, __PORT__usize);
    let second = net_connect(view, __PORT__usize);
    let one = net_wait(first, 10000usize);
    let marker = [111u8, 107u8];
    let staged = stdout_append(array_as_slice(marker));
    let two = net_wait(second, 10000usize);
    net_close(first) == 0usize && one == 0usize && two == 0usize && staged == 2usize
}

@id("main")
fn main() -> i64 { 0 }
"#;

/// Invocation deadline in milliseconds and the status `WAITS` ends with. The
/// waits take 20000 ms in total. `None` selects the default of 30000.
const DEADLINES: [(Option<u64>, Option<u32>); 5] = [
    (None, None),
    (Some(20_001), None),
    // The second wait ends exactly at the deadline.
    (Some(20_000), Some(5)),
    // The first wait is cut short.
    (Some(5_000), Some(5)),
    // Expired before the first operation.
    (Some(0), Some(1)),
];

fn waits_fixture(deadline: Option<&str>) -> String {
    let deadline = deadline.map_or(String::new(), |value| format!(r#""deadline_ms":{value},"#));
    let silent = r#"{"host":"127.0.0.1","port":8080,"ready":false}"#;
    format!(
        r#"{{"schema":"semaprax.network-fixture.v1",{deadline}"connections":[{silent},{silent}]}}"#
    )
}

fn source(template: &str, port: u16, passes: usize) -> String {
    template
        .replace("__PORT__", &port.to_string())
        .replace("__PASSES__", &passes.to_string())
}

fn resolved(source: &str) -> hir::ResolvedProgram {
    let ast = parse(source, Path::new("network-chunks.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let program = hir::resolve(&ast).unwrap();
    hir::validate(&program).unwrap();
    program
}

fn interpret(source: &str, provider: &mut dyn NetworkProvider) -> HostedCommandResult {
    execute_network_command(
        &resolved(source),
        ENTRY,
        &HostedCommandInput::default(),
        provider,
        2_000_000,
    )
    .unwrap()
}

fn fixture(payload: &str) -> String {
    format!(
        r#"{{"schema":"semaprax.network-fixture.v1","connections":[{{"host":"127.0.0.1","port":8080,"recv":[{payload:?}]}}]}}"#
    )
}

/// Serve `payload` once. A client that stops early may reset the connection.
fn serve(payload: Vec<u8>) -> (u16, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.write_all(&payload);
    });
    (port, server)
}

fn expect_result(result: &HostedCommandResult, complete: bool) {
    assert_eq!(
        result.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(complete),
        "{result:?}"
    );
    let stdout: &[u8] = if complete { b"ok" } else { b"" };
    assert_eq!(result.stdout, stdout);
}

/// Payload, pass limit and whether the stream is complete. The complete one
/// needs 54 receives, above the 32 owned-byte sites of one static path.
fn cases() -> Vec<(&'static str, String, usize, bool)> {
    let whole = MESSAGE.repeat(MESSAGES);
    vec![
        ("split", whole.clone(), 100, true),
        ("unterminated", format!("{whole}n"), 100, false),
        ("exhausted", whole, 10, false),
        ("empty", String::new(), 100, false),
    ]
}

#[test]
fn fixture_and_tcp_parse_across_chunk_boundaries() {
    for (name, payload, passes, complete) in cases() {
        let mut provider = FixtureNetworkProvider::from_json(&fixture(&payload)).unwrap();
        let result = interpret(&source(PARSER, 8080, passes), &mut provider);
        eprintln!("fixture {name}");
        expect_result(&result, complete);

        let (port, server) = serve(payload.into_bytes());
        let result = interpret(
            &source(PARSER, port, passes),
            &mut TcpNetworkProvider::new(),
        );
        server.join().unwrap();
        eprintln!("tcp {name}");
        expect_result(&result, complete);
    }
    // A lead byte without its continuation cannot be written in a fixture.
    let (port, server) = serve(b"n\xc3n\n".to_vec());
    let result = interpret(&source(PARSER, port, 100), &mut TcpNetworkProvider::new());
    server.join().unwrap();
    expect_result(&result, false);
}

#[test]
fn cumulative_budget_fails_the_loop_and_discards_staged_output() {
    let (port, server) = serve(vec![b'x'; 1_048_577]);
    let result = interpret(&source(DRAIN, port, 0), &mut TcpNetworkProvider::new());
    server.join().unwrap();
    let CommandEvaluationOutcome::LanguageFailure(status) = &result.evaluation.outcome else {
        panic!("expected exhaustion: {result:?}");
    };
    assert_eq!(
        (status.domain_id(), status.code()),
        ("semaprax.network.v1", 4)
    );
    assert!(result.stdout.is_empty());
}

#[cfg(unix)]
#[test]
fn native_agrees_on_parsing_and_exhaustion() {
    use super::network_io_native::run_harness;

    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let native = |template: &str, payload: Vec<u8>, passes: usize| {
        let (port, server) = serve(payload);
        let program = resolved(&source(template, port, passes));
        let generated = semaprax::codegen::emit_hir_c_with_network_io(&program, ENTRY).unwrap();
        let outcome = run_harness(&generated, "network-chunks");
        server.join().unwrap();
        outcome
    };
    let mut streams = cases()
        .into_iter()
        .map(|(name, payload, passes, complete)| (name, payload.into_bytes(), passes, complete))
        .collect::<Vec<_>>();
    streams.push(("malformed", b"n\xc3n\n".to_vec(), 100, false));
    for (name, payload, passes, complete) in streams {
        let outcome = native(PARSER, payload, passes);
        assert!(outcome.ok && outcome.success, "{name}: {outcome:?}");
        assert_eq!(outcome.matched, complete, "{name}");
        let stdout: &[u8] = if complete { b"ok" } else { b"" };
        assert_eq!(outcome.stdout, stdout, "{name}");
    }
    let outcome = native(DRAIN, vec![b'x'; 1_048_577], 0);
    assert!(!outcome.success, "{outcome:?}");
    assert_eq!(
        (outcome.domain.as_str(), outcome.code),
        ("semaprax.network.v1", 4)
    );
    assert!(outcome.stdout.is_empty());
}

#[test]
fn wasm_agrees_and_settles_every_chunk() {
    use super::network_io_wasm::{emit, run_facade};

    for (name, payload, passes, complete) in cases() {
        let bytes = emit(&source(PARSER, 8080, passes), "network-chunks.spx", ENTRY);
        if !crate::backend_tools::command_available("node") {
            return;
        }
        let (valid, record) = run_facade(&bytes, ENTRY, Some(&fixture(&payload)), None);
        assert!(valid, "{name}");
        let (value, stdout) = if complete { ("1", "6f6b") } else { ("0", "-") };
        // The trailing zeros are live chunks, live handles and dirty staging.
        assert_eq!(record, ["ok", value, stdout, "-", "0", "0", "0"], "{name}");
    }
}

fn expect_network_failure(result: &HostedCommandResult, code: u32) {
    let CommandEvaluationOutcome::LanguageFailure(status) = &result.evaluation.outcome else {
        panic!("expected network failure {code}: {result:?}");
    };
    assert_eq!(
        (status.domain_id(), status.code()),
        ("semaprax.network.v1", code)
    );
    assert!(result.stdout.is_empty());
}

#[test]
fn fixture_waits_share_one_invocation_deadline() {
    let program = source(WAITS, 8080, 0);
    for (deadline, failure) in DEADLINES {
        let document = waits_fixture(deadline.map(|value| value.to_string()).as_deref());
        let mut provider = FixtureNetworkProvider::from_json(&document).unwrap();
        let result = interpret(&program, &mut provider);
        eprintln!("fixture deadline {deadline:?}");
        match failure {
            None => expect_result(&result, true),
            Some(code) => expect_network_failure(&result, code),
        }
    }
    for malformed in ["-1", "30001", "1.5", "\"1\"", "null"] {
        let error = FixtureNetworkProvider::from_json(&waits_fixture(Some(malformed))).unwrap_err();
        assert_eq!(error.code, "SPX-F110", "{malformed}");
    }
}

/// Every reading of this clock takes one second.
#[derive(Debug, Default)]
struct SteppingClock(AtomicU64);

impl MonotonicClock for SteppingClock {
    fn elapsed_nanos(&self) -> u128 {
        u128::from(self.0.fetch_add(1, Ordering::SeqCst)) * 1_000_000_000
    }
}

#[test]
fn tcp_receive_loop_cannot_renew_the_invocation_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < end =>
                {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => return,
            }
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let _ = stream.write_all(MESSAGE.repeat(MESSAGES).as_bytes());
        // Settlement closes the connection; the timeout also bounds a failed test.
        let _ = stream.read_to_end(&mut Vec::new());
    });
    let policy =
        DeadlinePolicy::with_clock(Duration::from_secs(30), Arc::new(SteppingClock::default()));
    let mut provider = TcpNetworkProvider::new().with_deadline_policy(policy);
    // All data is ready, and each receive alone is well inside the budget, but
    // the complete stream needs 54 of them.
    let result = interpret(&source(PARSER, port, 100), &mut provider);
    server.join().unwrap();
    expect_network_failure(&result, 5);
}

/// Returns a successful byte only after the invocation deadline has expired.
struct LateRead {
    clock: Arc<ScriptedClock>,
    settled: bool,
}

impl NetworkProvider for LateRead {
    fn start_invocation(&mut self) -> Option<semaprax::network_provider::Deadline> {
        Some(DeadlinePolicy::with_clock(Duration::from_millis(10), self.clock.clone()).start())
    }
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        Ok(ProviderConnection::new(1))
    }
    fn send(&mut self, _: ProviderConnection, bytes: &[u8]) -> Result<usize, NetworkFailure> {
        Ok(bytes.len())
    }
    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        self.clock.advance(Duration::from_millis(10));
        Ok(vec![b'x'])
    }
    fn wait(&mut self, _: ProviderConnection, _: u32) -> Result<WaitState, NetworkFailure> {
        Ok(WaitState::Readable)
    }
    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        Ok(())
    }
    fn settle(&mut self) {
        self.settled = true;
    }
}

#[test]
fn a_late_successful_receive_is_not_published() {
    let mut provider = LateRead {
        clock: Arc::new(ScriptedClock::new()),
        settled: false,
    };
    let result = interpret(&source(DRAIN, 8080, 0), &mut provider);
    expect_network_failure(&result, 5);
    assert!(provider.settled);
}

/// HTTPS-only providers retain their request-specific deadline and need no
/// stream invocation deadline.
struct HttpsOnly {
    settled: bool,
}
impl NetworkProvider for HttpsOnly {
    fn https_get(
        &mut self,
        _: &str,
        _: usize,
    ) -> Result<Vec<u8>, semaprax::network_provider::HttpFailure> {
        Ok(b"ok".to_vec())
    }
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("unexpected stream")
    }
    fn send(&mut self, _: ProviderConnection, _: &[u8]) -> Result<usize, NetworkFailure> {
        panic!("unexpected stream")
    }
    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        panic!("unexpected stream")
    }
    fn wait(&mut self, _: ProviderConnection, _: u32) -> Result<WaitState, NetworkFailure> {
        panic!("unexpected stream")
    }
    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        panic!("unexpected stream")
    }
    fn settle(&mut self) {
        self.settled = true;
    }
}

#[test]
fn https_only_provider_needs_no_stream_deadline() {
    let source = r#"module http.test;
permit { network.http }
@id("chunks.run") fn run() -> bool uses { network.http } {
    let url = [104u8, 116u8, 116u8, 112u8, 115u8, 58u8, 47u8, 47u8, 97u8];
    let response = https_get(array_as_slice(url), 16usize);
    byte_len(bytes_as_slice(response)) == 2usize
}
@id("main") fn main() -> i64 { 0 }
"#;
    let mut provider = HttpsOnly { settled: false };
    let result = interpret(source, &mut provider);
    assert_eq!(
        result.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    assert!(result.stdout.is_empty());
    assert!(provider.settled);
}

/// Implements the transport but no invocation deadline.
struct NoDeadline;

impl NetworkProvider for NoDeadline {
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("connect reached a refused provider")
    }
    fn send(&mut self, _: ProviderConnection, _: &[u8]) -> Result<usize, NetworkFailure> {
        panic!("send reached a refused provider")
    }
    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        panic!("receive reached a refused provider")
    }
    fn wait(&mut self, _: ProviderConnection, _: u32) -> Result<WaitState, NetworkFailure> {
        panic!("wait reached a refused provider")
    }
    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        panic!("close reached a refused provider")
    }
    fn settle(&mut self) {
        panic!("a refused provider has nothing to settle")
    }
}

#[test]
fn a_provider_without_an_invocation_deadline_is_refused_before_dispatch() {
    let error = execute_network_command(
        &resolved(&source(PARSER, 8080, 100)),
        ENTRY,
        &HostedCommandInput::default(),
        &mut NoDeadline,
        2_000_000,
    )
    .unwrap_err();
    assert_eq!(error.code, "SPX-F101");
    assert!(error.message.contains("invocation deadline"), "{error:?}");
}

/// Scripted time for the emitted adapter. Each readiness wait is interrupted
/// halfway, so a restarted timeout would take too long, and any wait past the
/// selected deadline ends the process with status 9.
#[cfg(unix)]
const SCRIPTED_TIME_C: &str = r#"
#include <sys/select.h>

static uint64_t spx_test_millis = UINT64_C(1000);
static bool spx_test_interrupted = false;

int clock_gettime(clockid_t clock_id, struct timespec *now) {
    (void)clock_id;
    now->tv_sec = (time_t)(spx_test_millis / UINT64_C(1000));
    now->tv_nsec = (long)(spx_test_millis % UINT64_C(1000)) * 1000000L;
    return 0;
}

int poll(struct pollfd *descriptors, nfds_t count, int timeout_ms) {
    (void)count;
    if ((descriptors[0].events & POLLOUT) != 0) {
        fd_set writable;
        FD_ZERO(&writable);
        FD_SET(descriptors[0].fd, &writable);
        return select(descriptors[0].fd + 1, NULL, &writable, NULL, NULL);
    }
    int step = spx_test_interrupted ? timeout_ms : timeout_ms / 2;
    spx_test_millis += (uint64_t)step;
    if (spx_test_millis > UINT64_C(1000) + SPX_NETWORK_OPERATION_DEADLINE_MILLIS_V1) _Exit(9);
    spx_test_interrupted = !spx_test_interrupted;
    if (!spx_test_interrupted) return 0;
    errno = EINTR;
    return -1;
}
"#;

#[cfg(unix)]
#[test]
fn native_waits_share_one_invocation_deadline() {
    use super::network_io_native::run_harness_with;

    if !crate::backend_tools::command_available("clang") {
        return;
    }
    // The backlog completes both handshakes. Nothing is ever sent.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let program = resolved(&source(WAITS, port, 0));
    let generated = semaprax::codegen::emit_hir_c_with_network_io(&program, ENTRY).unwrap();
    for (deadline, failure) in DEADLINES {
        let flag = deadline
            .map(|value| format!("-DSPX_NETWORK_OPERATION_DEADLINE_MILLIS_V1=UINT64_C({value})"));
        let flags = flag.as_deref().into_iter().collect::<Vec<_>>();
        let outcome = run_harness_with(&generated, "network-deadline", SCRIPTED_TIME_C, &flags);
        assert!(outcome.ok, "{deadline:?}: {outcome:?}");
        match failure {
            None => {
                assert!(outcome.matched, "{deadline:?}: {outcome:?}");
                assert_eq!(outcome.stdout, b"ok");
            }
            Some(code) => {
                assert!(!outcome.success, "{deadline:?}: {outcome:?}");
                assert_eq!(
                    (outcome.domain.as_str(), outcome.code),
                    ("semaprax.network.v1", code),
                    "{deadline:?}"
                );
                assert!(outcome.stdout.is_empty());
            }
        }
    }
}

/// A successful read that finishes at the deadline must not publish data.
#[cfg(unix)]
#[test]
fn native_late_successful_receive_is_not_published() {
    use super::network_io_native::run_harness_with;
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let program = resolved(&source(DRAIN, listener.local_addr().unwrap().port(), 0));
    let generated = semaprax::codegen::emit_hir_c_with_network_io(&program, ENTRY).unwrap();
    let injected = r#"
static uint64_t test_millis = UINT64_C(1000);
int clock_gettime(clockid_t id, struct timespec *now) {
    (void)id; now->tv_sec = (time_t)(test_millis / 1000);
    now->tv_nsec = (long)(test_millis % 1000) * 1000000L; return 0;
}
ssize_t recv(int fd, void *buffer, size_t length, int flags) {
    (void)fd; (void)flags; if (length == 0) return 0;
    ((unsigned char *)buffer)[0] = 'x'; test_millis += 30000; return 1;
}
"#;
    let outcome = run_harness_with(&generated, "network-late-read", injected, &[]);
    assert!(outcome.ok && !outcome.success, "{outcome:?}");
    assert_eq!(
        (outcome.domain.as_str(), outcome.code),
        ("semaprax.network.v1", 5)
    );
    assert!(outcome.stdout.is_empty());
}

/// Runs the published npm runtime once per deadline, then offers it each
/// malformed deadline.
const NPM_DRIVER: &str = r#"
import fs from 'node:fs';
import { createFixture, createInvocation, instantiate } from './semaprax.mjs';
const wasm = new Uint8Array(fs.readFileSync('app.wasm'));
const base = JSON.parse(fs.readFileSync('fixture.json', 'utf8'));
const run = async document => {
  try {
    const invocation = createInvocation([], new Uint8Array(), createFixture(document));
    const result = await instantiate(wasm, invocation);
    return `${result.result}:${new TextDecoder().decode(result.stdout)}`;
  } catch (error) {
    return error instanceof TypeError ? 'refused' : `${error.domain}:${error.code}`;
  }
};
for (const value of JSON.parse(fs.readFileSync('deadlines.json', 'utf8'))) {
  console.log(await run(value === 'default' ? base : { ...base, deadline_ms: value }));
}
for (const value of [-1, 30001, 1.5, '1', null]) {
  console.log(await run({ ...base, deadline_ms: value }));
}
"#;

#[test]
fn wasm_waits_share_one_invocation_deadline() {
    use super::network_io_wasm::{emit, export_symbol, run_facade};

    let bytes = emit(&source(WAITS, 8080, 0), "network-waits.spx", ENTRY);
    if !crate::backend_tools::command_available("node") {
        return;
    }
    let mut expected = Vec::new();
    for (deadline, failure) in DEADLINES {
        let document = waits_fixture(deadline.map(|value| value.to_string()).as_deref());
        let (valid, record) = run_facade(&bytes, ENTRY, Some(&document), None);
        assert!(valid);
        match failure {
            None => {
                assert_eq!(record, ["ok", "1", "6f6b", "-", "0", "0", "0"]);
                expected.push("true:ok".to_owned());
            }
            Some(code) => {
                let status = code.to_string();
                let status = status.as_str();
                assert_eq!(
                    record,
                    ["failure", status, status, "0", "0", "0", "0", "0"],
                    "{deadline:?}"
                );
                expected.push(format!("semaprax.network.v1:{code}"));
            }
        }
    }
    expected.extend(std::iter::repeat_n("refused".to_owned(), 5));

    // The npm package serves the same fixture through its own runtime.
    let runtime = include_str!("../../src/project/npm/network_runtime.mjs")
        .replace(
            "__SPX_HASH__",
            "(await import('node:crypto')).createHash('sha256').update((await import('node:fs')).readFileSync('app.wasm')).digest('hex')",
        )
        .replace("__SPX_COMMAND__", &format!("'{}'", export_symbol(ENTRY)));
    let deadlines = DEADLINES
        .iter()
        .map(|(deadline, _)| deadline.map_or("\"default\"".to_owned(), |value| value.to_string()))
        .collect::<Vec<_>>()
        .join(",");
    let root = crate::temp_dir::TempDir::new("network-deadline-npm");
    std::fs::write(root.join("app.wasm"), &bytes).unwrap();
    std::fs::write(root.join("semaprax.mjs"), runtime).unwrap();
    std::fs::write(root.join("driver.mjs"), NPM_DRIVER).unwrap();
    std::fs::write(root.join("fixture.json"), waits_fixture(None)).unwrap();
    std::fs::write(root.join("deadlines.json"), format!("[{deadlines}]")).unwrap();
    let output = std::process::Command::new("node")
        .arg("driver.mjs")
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let lines = String::from_utf8(output.stdout).unwrap();
    assert_eq!(lines.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn chunk_helpers_round_trip_and_keep_their_refusals() {
    let parser = source(PARSER, 8080, 100);
    let program = parse(&parser, Path::new("network-chunks.spx")).unwrap();
    let canonical = format::canonical(&program);
    let again = parse(&canonical, Path::new("network-chunks.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );

    let drain = source(DRAIN, 8080, 0);
    let held = "@id(\"chunks.held\")\nrecord Held {\n    @id(\"chunks.held.data\")\n    data: Bytes,\n}\n\n@id(\"chunks.keep\")\nfn keep(handle: usize) -> Held\n    uses { network.read }\n{\n    Held { data: net_recv(handle, 4usize) }\n}\n\n@id(\"chunks.run\")";
    for (name, refused, code) in [
        (
            "direct receive",
            drain.replace(
                "last = size(handle);",
                "let chunk = net_recv(handle, 4usize); last = 0usize;",
            ),
            "SPX-T270",
        ),
        (
            "receive in a condition",
            drain.replace("while last > 0usize", "while size(handle) > 0usize"),
            "SPX-T267",
        ),
        (
            "second allocation in the helper",
            drain.replace(
                "    byte_len(view)\n",
                "    let copied = bytes_copy(view);\n    byte_len(bytes_as_slice(copied))\n",
            ),
            "SPX-T267",
        ),
        (
            "chunk leaves the helper",
            drain.replace("@id(\"chunks.run\")", held).replace(
                "last = size(handle);",
                "let kept = keep(handle); last = 0usize;",
            ),
            "SPX-T252",
        ),
        (
            "missing authority",
            drain.replace(
                "    uses { network.connect, network.read, process.stdout.write }",
                "    uses { network.connect, process.stdout.write }",
            ),
            "SPX-E102",
        ),
    ] {
        assert_ne!(refused, drain, "{name}");
        let ast = parse(&refused, Path::new("network-chunks-refused.spx")).unwrap();
        let diagnostics = verify::verify(&ast);
        assert!(
            diagnostics.iter().any(|item| item.code == code),
            "{name}: {diagnostics:?}"
        );
    }
}
