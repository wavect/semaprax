//! Checked SEMAPRAX WebSocket client: loopback TLS, and a scripted transport
//! that counts operations for denial, cancellation, deadline and backpressure.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[path = "../../src/network_provider/websocket/accept.rs"]
mod accept;
#[path = "../support/tls_loopback.rs"]
mod tls_loopback;
use accept::accept_key;
use semaprax::hosted_interpreter::{
    execute_network_command, HostedCommandInput, HostedCommandResult,
};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::network_provider::websocket::{WebSocketGrant, WebSocketLimits, WebSocketProvider};
use semaprax::network_provider::TcpNetworkProvider;
use semaprax::network_provider::{
    Deadline, DeadlinePolicy, NetworkFailure, NetworkProvider, ProviderConnection, ScriptedClock,
    WaitState,
};
use tls_loopback::trusted_loopback_tls_configs;

const SOURCE: &str = include_str!("../../examples/websocket-client/client.spx");

fn run(source: &str, provider: &mut dyn NetworkProvider) -> HostedCommandResult {
    let ast = semaprax::parse(source, std::path::Path::new("client.spx")).unwrap();
    let diagnostics = semaprax::verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let program = semaprax::hir::resolve(&ast).unwrap();
    let input = HostedCommandInput::default();
    execute_network_command(&program, "websocket.client.run", &input, provider, 100_000).unwrap()
}

fn assert_failed(result: &HostedCommandResult, domain: &str, code: u32) {
    let CommandEvaluationOutcome::LanguageFailure(status) = &result.evaluation.outcome else {
        panic!("expected a normalized failure: {result:?}");
    };
    assert_eq!((status.domain_id(), status.code()), (domain, code));
    assert!(result.stdout.is_empty());
}

fn upgrade_reply(request: &[u8]) -> Vec<u8> {
    let request = std::str::from_utf8(request).unwrap();
    assert!(request.starts_with("GET /chat HTTP/1.1\r\nHost: localhost"));
    for ambient in ["cookie:", "authorization:", "origin:"] {
        assert!(!request.to_ascii_lowercase().contains(ambient));
    }
    let key = request
        .split("\r\n")
        .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
        .unwrap();
    format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept_key(key)
    )
    .into_bytes()
}

/// One short masked client frame as its first byte and unmasked payload.
fn read_frame(stream: &mut impl Read) -> (u8, Vec<u8>) {
    let mut header = [0u8; 6];
    stream.read_exact(&mut header).unwrap();
    assert_eq!(header[1] & 0x80, 0x80, "client frames are masked");
    let mut payload = vec![0u8; usize::from(header[1] & 0x7f)];
    stream.read_exact(&mut payload).unwrap();
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= header[2 + index % 4];
    }
    (header[0], payload)
}

#[test]
fn checked_source_exchanges_messages_closes_and_reconnects_over_tls() {
    let (client, server) = trusted_loopback_tls_configs();
    let server = Arc::new(server);
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let worker = std::thread::spawn(move || {
        for round in 0..2 {
            let (socket, _) = listener.accept().unwrap();
            let limit = Some(Duration::from_secs(10));
            socket.set_read_timeout(limit).unwrap();
            let connection = rustls::ServerConnection::new(server.clone()).unwrap();
            let mut stream = rustls::StreamOwned::new(connection, socket);
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0u8; 1];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            stream.write_all(&upgrade_reply(&request)).unwrap();
            assert_eq!(read_frame(&mut stream), (0x81, b"hi".to_vec()));
            if round == 1 {
                stream.write_all(&[0x81, 2, b'o', b'k']).unwrap();
                stream.flush().unwrap();
                continue;
            }
            assert_eq!(read_frame(&mut stream), (0x82, vec![0, 255]));
            // Fragmented text with a ping in between, then a binary message.
            stream
                .write_all(&[0x01, 1, b'h', 0x89, 1, 7, 0x80, 1, b'i', 0x82, 2, 0, 255])
                .unwrap();
            stream.flush().unwrap();
            assert_eq!(read_frame(&mut stream), (0x8a, vec![7]));
            assert_eq!(read_frame(&mut stream), (0x88, vec![3, 232]));
            stream.write_all(&[0x88, 2, 3, 232]).unwrap();
            stream.flush().unwrap();
        }
    });
    let transport = TcpNetworkProvider::with_tls_config(Arc::new(client))
        .with_deadline_policy(DeadlinePolicy::new(Duration::from_secs(10)));
    let grant = WebSocketGrant::new(&format!("wss://localhost:{port}/chat")).unwrap();
    let mut provider = WebSocketProvider::new(
        transport,
        vec![grant],
        WebSocketLimits::default(),
        Arc::default(),
    )
    .unwrap();
    let endpoint = "net_tls_connect(array_as_slice(host), 443)";
    assert_eq!(SOURCE.matches(endpoint).count(), 2);
    let source = SOURCE.replace(
        endpoint,
        &format!("net_tls_connect(array_as_slice(host), {port})"),
    );
    let result = run(&source, &mut provider);
    assert_eq!(
        result.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    assert_eq!(result.stdout, b"\x01hi\x02\x00\xff\x08\x03\xe8\x01ok");
    worker.join().unwrap();
}

/// Shared observations of one scripted transport.
#[derive(Default)]
struct Log {
    /// Connects, sends, waits and receives.
    operations: usize,
    receives: usize,
    waits: usize,
    closes: usize,
    inbound: VecDeque<Vec<u8>>,
}

struct Scripted {
    log: Rc<RefCell<Log>>,
    clock: Arc<ScriptedClock>,
    /// Raised by the first idle wait, as another host thread would.
    cancel_on_idle: Option<Arc<AtomicBool>>,
}

impl NetworkProvider for Scripted {
    fn start_invocation(&mut self) -> Option<Deadline> {
        let clock = self.clock.clone();
        Some(DeadlinePolicy::with_clock(Duration::from_secs(1), clock).start())
    }
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("a cleartext connection must never reach the transport")
    }
    fn connect_tls(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        self.log.borrow_mut().operations += 1;
        Ok(ProviderConnection::new(1))
    }
    fn send(&mut self, _: ProviderConnection, bytes: &[u8]) -> Result<usize, NetworkFailure> {
        let mut log = self.log.borrow_mut();
        log.operations += 1;
        if bytes.starts_with(b"GET ") {
            log.inbound.push_front(upgrade_reply(bytes));
        }
        Ok(bytes.len())
    }
    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        let mut log = self.log.borrow_mut();
        log.operations += 1;
        log.receives += 1;
        Ok(log.inbound.pop_front().unwrap_or_default())
    }
    fn wait(&mut self, _: ProviderConnection, ms: u32) -> Result<WaitState, NetworkFailure> {
        let mut log = self.log.borrow_mut();
        log.operations += 1;
        log.waits += 1;
        if !log.inbound.is_empty() {
            return Ok(WaitState::Readable);
        }
        self.clock.advance(Duration::from_millis(u64::from(ms)));
        if let Some(flag) = &self.cancel_on_idle {
            flag.store(true, Ordering::SeqCst);
        }
        Ok(WaitState::Timeout)
    }
    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        self.log.borrow_mut().closes += 1;
        Ok(())
    }
    fn settle(&mut self) {}
}

struct Harness {
    provider: WebSocketProvider<Scripted>,
    log: Rc<RefCell<Log>>,
    clock: Arc<ScriptedClock>,
    cancelled: Arc<AtomicBool>,
}

fn scripted(grants: &[&str], inbound: &[&[u8]], cancel_on_idle: bool) -> Harness {
    let log = Rc::new(RefCell::new(Log {
        inbound: inbound.iter().map(|chunk| chunk.to_vec()).collect(),
        ..Log::default()
    }));
    let clock = Arc::new(ScriptedClock::new());
    let cancelled = Arc::new(AtomicBool::new(false));
    let transport = Scripted {
        log: log.clone(),
        clock: clock.clone(),
        cancel_on_idle: cancel_on_idle.then(|| cancelled.clone()),
    };
    let grants = grants
        .iter()
        .map(|url| WebSocketGrant::new(url).unwrap())
        .collect();
    let limits = WebSocketLimits {
        max_connections: 1,
        ..WebSocketLimits::default()
    };
    let provider = WebSocketProvider::new(transport, grants, limits, cancelled.clone()).unwrap();
    Harness {
        provider,
        log,
        clock,
        cancelled,
    }
}

const GRANT: &[&str] = &["wss://localhost/chat"];
const SERVICE: &str = "semaprax.network-service.v1";
const NETWORK: &str = "semaprax.network.v1";

#[test]
fn missing_authority_and_early_cancellation_perform_no_network_operation() {
    let none: &[&str] = &[];
    let others: &[&str] = &["wss://localhost:444/chat", "wss://other.test/chat"];
    for grants in [none, others] {
        let mut harness = scripted(grants, &[], false);
        assert_failed(&run(SOURCE, &mut harness.provider), SERVICE, 6);
        assert_eq!(harness.log.borrow().operations, 0);
    }
    let mut harness = scripted(GRANT, &[], false);
    // The reconnect stays TLS, which the service profile requires.
    let cleartext = SOURCE.replacen("net_tls_connect", "net_connect", 1);
    assert_failed(&run(&cleartext, &mut harness.provider), NETWORK, 6);
    assert_eq!(harness.log.borrow().operations, 0);

    harness.cancelled.store(true, Ordering::SeqCst);
    assert_failed(&run(SOURCE, &mut harness.provider), SERVICE, 1);
    assert_eq!(harness.log.borrow().operations, 0);
}

#[test]
fn cancellation_and_the_deadline_end_a_blocked_receive() {
    let mut harness = scripted(GRANT, &[], true);
    assert_failed(&run(SOURCE, &mut harness.provider), NETWORK, 5);
    assert!(
        harness.clock_millis() < 1_000,
        "cancelled before the deadline"
    );
    assert_eq!(harness.log.borrow().closes, 1);

    let mut harness = scripted(GRANT, &[], false);
    assert_failed(&run(SOURCE, &mut harness.provider), NETWORK, 5);
    assert_eq!(harness.clock_millis(), 1_000);
    assert_eq!(harness.log.borrow().closes, 1);
}

impl Harness {
    fn clock_millis(&self) -> u128 {
        use semaprax::network_provider::MonotonicClock as _;
        self.clock.elapsed_nanos() / 1_000_000
    }
}

#[test]
fn an_invalid_frame_ends_the_connection_and_reconnects_are_bounded() {
    let mut harness = scripted(GRANT, &[&[0x81, 1, 0xff]], false);
    assert_failed(&run(SOURCE, &mut harness.provider), NETWORK, 5);
    assert_eq!(harness.log.borrow().closes, 1);

    // The first exchange succeeds; the reconnect exceeds one connection.
    let replies: &[u8] = &[0x81, 2, b'h', b'i', 0x82, 2, 0, 255, 0x88, 2, 3, 232];
    let mut harness = scripted(GRANT, &[replies], false);
    assert_failed(&run(SOURCE, &mut harness.provider), SERVICE, 4);
}

#[test]
fn unread_messages_stop_further_transport_reads() {
    let first: &[u8] = &[0x81, 1, b'a', 0x81, 1, b'b'];
    let mut harness = scripted(GRANT, &[first, &[0x81, 1, b'c']], false);
    let provider = &mut harness.provider;
    provider.start_invocation().unwrap();
    let connection = provider.connect_tls("localhost", 443).unwrap();
    for _ in 0..3 {
        assert_eq!(provider.wait(connection, 10), Ok(WaitState::Readable));
    }
    // A receive that is too small refuses without losing the message.
    assert_eq!(
        provider.recv(connection, 1),
        Err(NetworkFailure::CapacityExceeded)
    );
    assert_eq!(provider.recv(connection, 8), Ok(b"\x01a".to_vec()));
    assert_eq!(provider.recv(connection, 8), Ok(b"\x01b".to_vec()));
    // One receive for the upgrade response, one for the first chunk.
    assert_eq!(harness.log.borrow().receives, 2);
    assert_eq!(provider.recv(connection, 8), Ok(b"\x01c".to_vec()));
    assert_eq!(provider.wait(connection, 120), Ok(WaitState::Timeout));
    assert_eq!(harness.clock_millis(), 120);
}

#[test]
fn a_ready_poll_does_not_restart_the_wait() {
    let mut harness = scripted(GRANT, &[&[0x81, 1, b'a']], false);
    harness.provider.start_invocation().unwrap();
    let connection = harness.provider.connect_tls("localhost", 443).unwrap();
    let before = harness.log.borrow().waits;
    assert_eq!(
        harness.provider.wait(connection, 10),
        Ok(WaitState::Readable)
    );
    assert_eq!(harness.log.borrow().waits - before, 1);
    assert_eq!(harness.provider.recv(connection, 8), Ok(b"\x01a".to_vec()));
}
