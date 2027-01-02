//! A stateful HTTP handler that streams its replies from checked source.
//!
//! The accept loop owns the listener and every connection. It lends one
//! connection handle and the program state to `handle`, which can read and
//! write but not connect, listen or accept. Fixture cases run on virtual time;
//! one case runs the same program over loopback TCP.

use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use semaprax::hosted_interpreter::{
    execute_network_command, HostedCommandInput, HostedCommandResult,
};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::network_provider::{
    Deadline, DeadlinePolicy, FixtureNetworkProvider, NetworkFailure, NetworkProvider,
    ProviderConnection, ProviderListener, ScriptedClock, TcpNetworkProvider, WaitState,
};
use semaprax::{format, graph, hir, parse, verify};

const ENTRY: &str = "handler.run";
const PORT: u16 = 8080;
const GET: &str = "GET / HTTP/1.1\r\nHost: local\r\n\r\n";
const HEAD: &str =
    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n8\r\ncount=";
const LAST: &str = "5\r\ndone\n\r\n0\r\n\r\n";
const REFUSED: &str =
    "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const HANDLER: &str = r#"
module test.http_handler;

permit { network.accept, network.connect, network.listen, network.read, network.write }

@id("handler.state")
record State {
    @id("handler.state.served")
    served: usize,
    @id("handler.state.cancelled")
    cancelled: usize,
    @id("handler.state.dropped")
    dropped: usize,
}

@id("handler.head")
record Head {
    @id("handler.head.matched")
    matched: usize,
    @id("handler.head.size")
    size: usize,
    @id("handler.head.get")
    get: bool,
    @id("handler.head.phase")
    phase: usize,
}

@id("handler.method_byte")
fn method_byte(index: usize, byte: u8) -> bool
{
    if index == 0usize { byte == 71u8 } else { if index == 1usize { byte == 69u8 } else { if index == 2usize { byte == 84u8 } else { index > 3usize || byte == 32u8 } } }
}

@id("handler.scan")
fn scan(head: Head, byte: u8) -> Head
{
    let even = head.matched == 0usize || head.matched == 2usize;
    let expected = if even { 13u8 } else { 10u8 };
    let matched = if byte == expected { head.matched + 1usize } else { if byte == 13u8 { 1usize } else { 0usize } };
    let get = head.get && method_byte(head.size, byte);
    let phase = if matched == 4usize { 1usize } else { if head.size >= 1023usize { 2usize } else { 0usize } };
    head with { matched: matched, size: head.size + 1usize, get: get, phase: phase }
}

@id("handler.abandon")
fn abandon(head: Head) -> Head
{
    head with { phase: 2usize }
}

@id("handler.read_head")
fn read_head(peer: usize, head: Head) -> Head
    uses { network.read }
{
    let chunk = net_recv(peer, 256usize);
    let view = bytes_as_slice(chunk);
    let size = byte_len(view);
    if size == 0usize {
        return abandon(head);
    }
    let mut next = head;
    let mut index = 0usize;
    while index < size && next.phase == 0usize {
        let byte = match byte_get(view, index) { Option::Some { value: item } => item, Option::None {} => 0u8, };
        next = scan(next, byte);
        index = index + 1usize;
        0
    }
    next
}

@id("handler.drain")
fn drain(peer: usize) -> usize
    uses { network.read }
{
    let chunk = net_recv(peer, 256usize);
    byte_len(bytes_as_slice(chunk))
}

@id("handler.send_first")
fn send_first(peer: usize, served: usize) -> usize
    uses { network.write }
{
    let head = __HEAD__;
    let digits = [48u8, 49u8, 50u8, 51u8, 52u8, 53u8, 54u8, 55u8];
    let tail = [10u8, 13u8, 10u8];
    let view = array_as_slice(digits);
    let digit = byte_range(view, served, served + 1usize);
    let opened = net_send(peer, array_as_slice(head));
    let counted = net_send(peer, digit);
    opened + counted + net_send(peer, array_as_slice(tail))
}

@id("handler.send_block")
fn send_block(peer: usize) -> usize
    uses { network.write }
{
    let size = [52u8, 48u8, 48u8, 13u8, 10u8];
    let block = [120u8; 1024];
    let tail = [13u8, 10u8];
    let opened = net_send(peer, array_as_slice(size));
    let filled = net_send(peer, array_as_slice(block));
    opened + filled + net_send(peer, array_as_slice(tail))
}

@id("handler.send_last")
fn send_last(peer: usize) -> usize
    uses { network.write }
{
    let last = __LAST__;
    net_send(peer, array_as_slice(last))
}

@id("handler.refuse")
fn refuse(peer: usize) -> usize
    uses { network.write }
{
    let refusal = __REFUSED__;
    net_send(peer, array_as_slice(refusal))
}

@id("handler.handle")
fn handle(peer: usize, state: State) -> State
    uses { network.read, network.write }
{
    let mut head = Head { matched: 0usize, size: 0usize, get: true, phase: 0usize };
    let mut passes = 0usize;
    while head.phase == 0usize && passes < 16usize {
        passes = passes + 1usize;
        let ready = net_wait(peer, 2000usize);
        head = if ready == 0usize { abandon(head) } else { read_head(peer, head) };
        0
    }
    if head.phase != 1usize {
        return state with { dropped: state.dropped + 1usize };
    }
    if !head.get {
        let refused = refuse(peer);
        return state with { dropped: state.dropped + 1usize };
    }
    let served = state.served + 1usize;
    let first = send_first(peer, served);
    let signal = net_wait(peer, 2000usize);
    if signal == 2usize {
        return state with { served: served, cancelled: state.cancelled + 1usize };
    }
    let drained = if signal == 1usize { drain(peer) } else { 0usize };
    let mut blocks = 0usize;
    while blocks < __BLOCKS__usize {
        let filled = send_block(peer);
        blocks = blocks + 1usize;
        0
    }
    let last = send_last(peer);
    state with { served: served }
}

@id("handler.run")
fn run() -> bool
    uses { network.accept, network.connect, network.listen, network.read, network.write }
{
    let host = [49u8, 50u8, 55u8, 46u8, 48u8, 46u8, 48u8, 46u8, 49u8];
    let listener = net_listen(array_as_slice(host), __PORT__usize);
    let mut state = State { served: 0usize, cancelled: 0usize, dropped: 0usize };
    let mut accepted = 0usize;
    let mut serving = true;
    while serving && accepted < __REQUESTS__usize {
        let ready = net_wait(listener, 2000usize);
        serving = ready == 1usize;
        let peer = if serving { net_accept(listener) } else { 0usize };
        state = if serving { handle(peer, state) } else { state };
        let closed = if serving { net_close(peer) } else { 0usize };
        accepted = accepted + 1usize;
        0
    }
    let stopped = net_close_listener(listener);
    stopped == 0usize && state.served == __SERVED__usize && state.cancelled == __CANCELLED__usize && state.dropped == __DROPPED__usize
}

@id("main")
fn main() -> i64 { 0 }
"#;

/// What the program accepts and the state it must end with.
#[derive(Clone, Copy)]
struct Plan {
    requests: usize,
    blocks: usize,
    served: usize,
    cancelled: usize,
    dropped: usize,
}

const ONE_REPLY: Plan = Plan {
    requests: 1,
    blocks: 0,
    served: 1,
    cancelled: 0,
    dropped: 0,
};

fn array(text: &str) -> String {
    let bytes = text.bytes().map(|byte| format!("{byte}u8"));
    format!("[{}]", bytes.collect::<Vec<_>>().join(", "))
}

fn source(port: u16, plan: Plan) -> String {
    HANDLER
        .replace("__HEAD__", &array(HEAD))
        .replace("__LAST__", &array(LAST))
        .replace("__REFUSED__", &array(REFUSED))
        .replace("__PORT__", &port.to_string())
        .replace("__REQUESTS__", &plan.requests.to_string())
        .replace("__BLOCKS__", &plan.blocks.to_string())
        .replace("__SERVED__", &plan.served.to_string())
        .replace("__CANCELLED__", &plan.cancelled.to_string())
        .replace("__DROPPED__", &plan.dropped.to_string())
}

fn first_chunk(count: usize) -> String {
    format!("{HEAD}{count}\n\r\n")
}

fn resolved(source: &str) -> hir::ResolvedProgram {
    let ast = parse(source, Path::new("http-handler.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let program = hir::resolve(&ast).unwrap();
    hir::validate(&program).unwrap();
    program
}

fn run(source: &str, provider: &mut dyn NetworkProvider) -> HostedCommandResult {
    execute_network_command(
        &resolved(source),
        ENTRY,
        &HostedCommandInput::default(),
        provider,
        2_000_000,
    )
    .unwrap()
}

fn expect_true(result: &HostedCommandResult) {
    assert_eq!(
        result.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(true),
        "{result:?}"
    );
}

fn expect_failure(result: &HostedCommandResult, domain: &str, code: u32) {
    let CommandEvaluationOutcome::LanguageFailure(status) = &result.evaluation.outcome else {
        panic!("expected {domain}:{code}: {result:?}");
    };
    assert_eq!((status.domain_id(), status.code()), (domain, code));
}

/// Replays a fixture and records what the program sent and released. With a
/// `slow` clock every send takes four seconds of a ten second invocation.
struct Recorder {
    inner: FixtureNetworkProvider,
    slow: Option<Arc<ScriptedClock>>,
    sends: Vec<(u64, Vec<u8>)>,
    closed: usize,
    accepted: usize,
    listeners_closed: usize,
    settled: usize,
}

impl Recorder {
    fn new(peers: &[serde_json::Value], deadline_ms: u64) -> Self {
        let document = serde_json::json!({
            "schema": "semaprax.network-fixture.v2",
            "deadline_ms": deadline_ms,
            "connections": [],
            "listeners": [{"host": "127.0.0.1", "port": PORT, "accept": peers}],
        });
        Self {
            inner: FixtureNetworkProvider::from_json(&document.to_string()).unwrap(),
            slow: None,
            sends: Vec::new(),
            closed: 0,
            accepted: 0,
            listeners_closed: 0,
            settled: 0,
        }
    }

    /// Everything one accepted peer received. Peers count from 0.
    fn reply(&self, peer: u64) -> String {
        let bytes = self
            .sends
            .iter()
            .filter(|(token, _)| *token == peer)
            .flat_map(|(_, bytes)| bytes.iter().copied())
            .collect();
        String::from_utf8(bytes).unwrap()
    }
}

impl NetworkProvider for Recorder {
    fn start_invocation(&mut self) -> Option<Deadline> {
        match &self.slow {
            Some(clock) => {
                Some(DeadlinePolicy::with_clock(Duration::from_secs(10), clock.clone()).start())
            }
            None => self.inner.start_invocation(),
        }
    }
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("a handler never connects out")
    }
    fn listen(&mut self, host: &str, port: u16) -> Result<ProviderListener, NetworkFailure> {
        self.inner.listen(host, port)
    }
    fn wait_listener(
        &mut self,
        listener: ProviderListener,
        timeout_ms: u32,
    ) -> Result<WaitState, NetworkFailure> {
        self.inner.wait_listener(listener, timeout_ms)
    }
    fn accept(&mut self, listener: ProviderListener) -> Result<ProviderConnection, NetworkFailure> {
        self.accepted += 1;
        self.inner.accept(listener)
    }
    fn close_listener(&mut self, listener: ProviderListener) -> Result<(), NetworkFailure> {
        self.listeners_closed += 1;
        self.inner.close_listener(listener)
    }
    fn send(&mut self, peer: ProviderConnection, bytes: &[u8]) -> Result<usize, NetworkFailure> {
        if let Some(clock) = &self.slow {
            clock.advance(Duration::from_secs(4));
        }
        self.sends.push((peer.token(), bytes.to_vec()));
        self.inner.send(peer, bytes)
    }
    fn recv(&mut self, peer: ProviderConnection, max: usize) -> Result<Vec<u8>, NetworkFailure> {
        self.inner.recv(peer, max)
    }
    fn wait(
        &mut self,
        peer: ProviderConnection,
        timeout_ms: u32,
    ) -> Result<WaitState, NetworkFailure> {
        self.inner.wait(peer, timeout_ms)
    }
    fn close(&mut self, peer: ProviderConnection) -> Result<(), NetworkFailure> {
        self.closed += 1;
        self.inner.close(peer)
    }
    fn settle(&mut self) {
        self.settled += 1;
        self.inner.settle();
    }
}

/// A peer that sends `chunks` and then closes its side.
fn peer(chunks: &[&str]) -> serde_json::Value {
    serde_json::json!({"host": "peer", "port": 1, "recv": chunks})
}

/// A peer that sends one more byte after the first chunk, so it is still there
/// when the handler looks.
fn patient_peer() -> serde_json::Value {
    peer(&[&GET[..7], &GET[7..], "."])
}

#[test]
fn fixture_replays_state_streaming_cancellation_and_idle_shutdown() {
    let silent = serde_json::json!({"host": "peer", "port": 1, "ready": false, "recv": [GET]});
    let peers = [
        patient_peer(),
        peer(&[GET]),
        silent,
        peer(&[&GET.replace("GET", "POST")]),
        patient_peer(),
    ];
    // Fewer peers than requests: an idle listener ends the loop.
    let plan = Plan {
        requests: 7,
        blocks: 0,
        served: 3,
        cancelled: 1,
        dropped: 2,
    };
    let replay = || {
        let mut provider = Recorder::new(&peers, 30_000);
        expect_true(&run(&source(PORT, plan), &mut provider));
        provider
    };
    let provider = replay();
    assert_eq!(provider.reply(0), first_chunk(1) + LAST);
    // Cancelled after the first chunk. The state it changed survives.
    assert_eq!(provider.reply(1), first_chunk(2));
    assert_eq!(provider.reply(2), "");
    assert_eq!(provider.reply(3), REFUSED);
    assert_eq!(provider.reply(4), first_chunk(3) + LAST);
    assert_eq!(
        (provider.closed, provider.listeners_closed, provider.settled),
        (5, 1, 1)
    );
    assert_eq!(replay().sends, provider.sends);
}

#[test]
fn time_byte_and_connection_limits_fail_closed_and_settle() {
    // The invocation deadline ends an idle listener wait.
    let mut provider = Recorder::new(&[], 1_000);
    let result = run(&source(PORT, ONE_REPLY), &mut provider);
    expect_failure(&result, "semaprax.network.v1", 5);
    assert_eq!((provider.listeners_closed, provider.settled), (0, 1));

    // A slow reader: the third send ends after the deadline.
    let mut provider = Recorder::new(&[patient_peer()], 30_000);
    provider.slow = Some(Arc::new(ScriptedClock::new()));
    let result = run(&source(PORT, ONE_REPLY), &mut provider);
    expect_failure(&result, "semaprax.network.v1", 5);
    assert_eq!(provider.sends.len(), 3);
    assert_eq!((provider.closed, provider.settled), (0, 1));

    // The reply passes the 1 MiB transfer budget.
    let endless = Plan {
        blocks: 1_100,
        ..ONE_REPLY
    };
    let mut provider = Recorder::new(&[patient_peer()], 30_000);
    let result = run(&source(PORT, endless), &mut provider);
    expect_failure(&result, "semaprax.network.v1", 4);
    let sent = provider.sends.iter().map(|(_, bytes)| bytes.len());
    assert!(sent.sum::<usize>() <= 1_048_576);
    assert_eq!((provider.closed, provider.settled), (0, 1));

    // The listener takes one of eight handles, so an eighth peer has none.
    let crowd = Plan {
        requests: 8,
        ..ONE_REPLY
    };
    let mut provider = Recorder::new(&vec![peer(&[]); 8], 30_000);
    let result = run(&source(PORT, crowd), &mut provider);
    expect_failure(&result, "semaprax.network-service.v1", 4);
    assert_eq!(
        (provider.accepted, provider.closed, provider.settled),
        (7, 7, 1)
    );
}

/// Connect once the server listens, send a request and read the first chunk.
fn open(address: SocketAddr, count: usize) -> std::io::Result<TcpStream> {
    let end = Instant::now() + Duration::from_secs(5);
    let mut stream = loop {
        match TcpStream::connect_timeout(&address, Duration::from_secs(5)) {
            Ok(stream) => break stream,
            Err(error) if error.kind() == ErrorKind::ConnectionRefused && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error),
        }
    };
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(GET.as_bytes())?;
    let mut first = vec![0u8; first_chunk(count).len()];
    stream.read_exact(&mut first)?;
    assert_eq!(String::from_utf8_lossy(&first), first_chunk(count));
    Ok(stream)
}

/// The signal byte is sent only after the first chunk arrived, so the reply
/// cannot have been complete by then.
fn finish(mut stream: TcpStream) -> std::io::Result<Vec<u8>> {
    stream.write_all(b".")?;
    let mut rest = Vec::new();
    stream.take(1_024).read_to_end(&mut rest)?;
    Ok(rest)
}

#[test]
fn loopback_streams_before_completion_and_keeps_state_across_a_cancellation() {
    let reservation = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = reservation.local_addr().unwrap();
    drop(reservation);
    let client = std::thread::spawn(move || -> std::io::Result<[Vec<u8>; 2]> {
        let first = finish(open(address, 1)?)?;
        drop(open(address, 2)?);
        let last = finish(open(address, 3)?)?;
        Ok([first, last])
    });
    let plan = Plan {
        requests: 3,
        blocks: 0,
        served: 3,
        cancelled: 1,
        dropped: 0,
    };
    let result = run(
        &source(address.port(), plan),
        &mut TcpNetworkProvider::new(),
    );
    let replies = client.join().unwrap().unwrap();
    expect_true(&result);
    assert_eq!(replies, [LAST.as_bytes(), LAST.as_bytes()]);
}

#[test]
fn the_handler_round_trips_and_keeps_its_authority_narrow() {
    let accepted = source(PORT, ONE_REPLY);
    let program = parse(&accepted, Path::new("http-handler.spx")).unwrap();
    let canonical = format::canonical(&program);
    let again = parse(&canonical, Path::new("http-handler.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
    // Native has no listener operations.
    assert!(semaprax::codegen::emit_hir_c_with_network_io(&resolved(&accepted), ENTRY).is_err());

    let granted = "-> State\n    uses { network.read, network.write }";
    for (uses, code) in [
        ("uses { network.read }", "SPX-E102"),
        (
            "uses { network.connect, network.read, network.write }",
            "SPX-T252",
        ),
        (
            "uses { network.accept, network.read, network.write }",
            "SPX-T252",
        ),
    ] {
        let refused = accepted.replace(granted, &format!("-> State\n    {uses}"));
        assert_ne!(refused, accepted);
        let ast = parse(&refused, Path::new("http-handler.spx")).unwrap();
        let diagnostics = verify::verify(&ast);
        assert!(
            diagnostics.iter().any(|item| item.code == code),
            "{uses}: {diagnostics:?}"
        );
    }
}
