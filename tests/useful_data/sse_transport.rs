//! Exercise the checked client over loopback TLS and replay wire bytes offline.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[path = "../support/tls_loopback.rs"]
mod tls_loopback;

use semaprax::hosted_interpreter::{
    execute_network_command, HostedCommandInput, HostedCommandResult,
};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::network_provider::sse::{SseGrant, SseProvider};
use semaprax::network_provider::{
    Deadline, DeadlinePolicy, MonotonicClock, NetworkFailure, NetworkProvider, ProviderConnection,
    ScriptedClock, TcpNetworkProvider, WaitState,
};

const SOURCE: &str = include_str!("../../examples/sse-client/client.spx");
const URL: &str = "https://localhost/events";
const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n";
const EVENT: &[u8] = b"update\n7\nhello\nworld";

fn run(source: &str, provider: &mut dyn NetworkProvider) -> HostedCommandResult {
    let ast = semaprax::parse(source, std::path::Path::new("client.spx")).unwrap();
    let diagnostics = semaprax::verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let program = semaprax::hir::resolve(&ast).unwrap();
    execute_network_command(
        &program,
        "sse.client.run",
        &HostedCommandInput::default(),
        provider,
        100_000,
    )
    .unwrap()
}

fn assert_failure(result: HostedCommandResult, domain: &str, code: u32) {
    let CommandEvaluationOutcome::LanguageFailure(status) = &result.evaluation.outcome else {
        panic!("expected language failure: {result:?}");
    };
    assert_eq!((status.domain_id(), status.code()), (domain, code));
    assert!(result.stdout.is_empty());
}

#[test]
fn checked_get_and_post_close_while_the_tls_response_is_still_open() {
    for post in [false, true] {
        let (client, server) = tls_loopback::trusted_loopback_tls_configs();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("https://localhost:{port}/events");
        let body = [0xa5; 8192];
        let grant = if post {
            SseGrant::post(&url, &body).unwrap()
        } else {
            SseGrant::get(&url, Some("6")).unwrap()
        };
        let worker = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            let limit = Some(Duration::from_secs(10));
            socket.set_read_timeout(limit).unwrap();
            socket.set_write_timeout(limit).unwrap();
            let connection = rustls::ServerConnection::new(Arc::new(server)).unwrap();
            let mut stream = rustls::StreamOwned::new(connection, socket);
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                assert!(request.len() < 8192);
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let request = String::from_utf8(request).unwrap().to_ascii_lowercase();
            assert!(request.contains("\r\naccept: text/event-stream\r\n"));
            assert!(!request.contains("authorization:") && !request.contains("cookie:"));
            if post {
                assert!(request.starts_with("post /events http/1.1\r\n"));
                assert!(request.contains("\r\ncontent-type: application/octet-stream\r\n"));
                assert!(request.contains("\r\ncontent-length: 8192\r\n"));
                let mut sent = [0; 8192];
                stream.read_exact(&mut sent).unwrap();
                assert_eq!(sent, body);
            } else {
                assert!(request.starts_with("get /events http/1.1\r\n"));
                assert!(request.contains("\r\nlast-event-id: 6\r\n"));
            }
            write!(stream, "{HEAD}Transfer-Encoding: chunked\r\n\r\n").unwrap();
            stream.flush().unwrap();
            std::thread::sleep(Duration::from_millis(30));
            let event = "event: update\nid: 7\ndata: hello\ndata: world\n\n";
            write!(stream, "{:x}\r\n{event}\r\n", event.len()).unwrap();
            stream.flush().unwrap();
            // No terminating chunk. Waiting for response completion would deadlock.
            match stream.read(&mut [0]) {
                Ok(0) => (),
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset
                    ) =>
                {
                    ()
                }
                other => panic!("expected client close, got {other:?}"),
            }
        });
        let transport = TcpNetworkProvider::with_tls_config(Arc::new(client))
            .with_deadline_policy(DeadlinePolicy::new(Duration::from_secs(5)));
        let mut provider = SseProvider::new(transport, grant, Arc::default());
        let source = SOURCE.replace(", 443)", &format!(", {port})"));
        assert_ne!(source, SOURCE);
        let result = run(&source, &mut provider);
        assert_eq!(
            result.evaluation.outcome,
            CommandEvaluationOutcome::ReturnedBool(true)
        );
        assert_eq!(result.stdout, EVENT);
        worker.join().unwrap();
    }
}

#[derive(Default)]
struct Log {
    inbound: VecDeque<Vec<u8>>,
    connects: usize,
    sends: usize,
    reads: usize,
    closes: usize,
    fail_write: bool,
}

struct Replay {
    log: Rc<RefCell<Log>>,
    clock: Arc<ScriptedClock>,
    cancel_on_idle: Option<Arc<AtomicBool>>,
}

impl NetworkProvider for Replay {
    fn start_invocation(&mut self) -> Option<Deadline> {
        Some(DeadlinePolicy::with_clock(Duration::from_secs(1), self.clock.clone()).start())
    }
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("cleartext transport")
    }
    fn connect_tls(&mut self, host: &str, port: u16) -> Result<ProviderConnection, NetworkFailure> {
        assert_eq!((host, port), ("localhost", 443));
        self.log.borrow_mut().connects += 1;
        Ok(ProviderConnection::new(1))
    }
    fn send(&mut self, _: ProviderConnection, bytes: &[u8]) -> Result<usize, NetworkFailure> {
        let mut log = self.log.borrow_mut();
        log.sends += 1;
        if log.fail_write {
            return Err(NetworkFailure::TransferFailed);
        }
        Ok(bytes.len())
    }
    fn recv(&mut self, _: ProviderConnection, max: usize) -> Result<Vec<u8>, NetworkFailure> {
        assert!((1..=4096).contains(&max));
        let mut log = self.log.borrow_mut();
        log.reads += 1;
        let mut bytes = log.inbound.pop_front().expect("read past scripted input");
        if bytes.len() > max {
            log.inbound.push_front(bytes.split_off(max));
        }
        Ok(bytes)
    }
    fn wait(&mut self, _: ProviderConnection, ms: u32) -> Result<WaitState, NetworkFailure> {
        if !self.log.borrow().inbound.is_empty() {
            return Ok(WaitState::Readable);
        }
        assert!(ms > 0);
        self.clock.advance(Duration::from_millis(ms.into()));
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
    provider: SseProvider<Replay>,
    log: Rc<RefCell<Log>>,
    clock: Arc<ScriptedClock>,
}

fn replay(grant: SseGrant, chunks: &[&[u8]], cancel_on_idle: bool) -> Harness {
    let mut inbound = VecDeque::new();
    for chunk in chunks {
        if chunk.is_empty() {
            inbound.push_back(Vec::new()); // Explicit transport EOF.
        } else {
            inbound.extend(chunk.chunks(4096).map(<[u8]>::to_vec));
        }
    }
    let log = Rc::new(RefCell::new(Log {
        inbound,
        ..Log::default()
    }));
    let clock = Arc::new(ScriptedClock::new());
    let cancelled = Arc::new(AtomicBool::new(false));
    let transport = Replay {
        log: log.clone(),
        clock: clock.clone(),
        cancel_on_idle: cancel_on_idle.then(|| cancelled.clone()),
    };
    Harness {
        provider: SseProvider::new(transport, grant, cancelled),
        log,
        clock,
    }
}

impl Harness {
    fn assert_single_request(&self) {
        let log = self.log.borrow();
        assert_eq!((log.connects, log.sends, log.closes), (1, 1, 1));
    }
}

#[test]
fn every_wire_split_preserves_utf8_crlf_multiline_data_and_resume_state() {
    let body = ": heartbeat\r\n\r\ndata: café\rdata: tea\r\nevent: drink\r\n\r\nid: 8\ndata: next\n\ndata: unfinished";
    let wire = format!(
        "{HEAD}Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
        body.len()
    );
    for split in 0..=wire.len() {
        let (a, b) = wire.as_bytes().split_at(split);
        let chunks: Vec<_> = [a, b].into_iter().filter(|c| !c.is_empty()).collect();
        let mut h = replay(SseGrant::get(URL, Some("7")).unwrap(), &chunks, false);
        let p = &mut h.provider;
        let _deadline = p.start_invocation();
        let conn = p.connect_tls("localhost", 443).unwrap();
        assert_eq!(p.send(conn, &[1]), Ok(1));
        assert_eq!(
            p.recv(conn, 65536).unwrap(),
            "drink\n7\ncafé\ntea".as_bytes(),
            "split {split}"
        );
        assert_eq!(p.recv(conn, 65536).unwrap(), b"message\n8\nnext");
        assert!(p.recv(conn, 65536).unwrap().is_empty());
        p.close(conn).unwrap();
        p.settle();
        h.assert_single_request();
    }
}

#[test]
fn completed_events_do_not_wait_for_more_transport_input() {
    for framing in [
        "".to_string(),
        format!("Content-Length: {}\r\n", "data: a\n\ndata: b\n\n".len()),
    ] {
        let wire = format!("{HEAD}{framing}\r\ndata: a\n\ndata: b\n\n");
        let mut h = replay(
            SseGrant::get(URL, None).unwrap(),
            &[wire.as_bytes(), b""],
            false,
        );
        let p = &mut h.provider;
        let _deadline = p.start_invocation();
        let conn = p.connect_tls("localhost", 443).unwrap();
        assert_eq!(p.send(conn, &[1]), Ok(1));
        assert_eq!(p.recv(conn, 65536).unwrap(), b"message\n\na");
        assert_eq!(p.recv(conn, 65536).unwrap(), b"message\n\nb");
        assert_eq!(h.log.borrow().reads, 1);
        assert!(p.recv(conn, 65536).unwrap().is_empty());
        assert_eq!(h.log.borrow().reads, if framing.is_empty() { 2 } else { 1 });
        p.close(conn).unwrap();
        p.settle();
        h.assert_single_request();
    }
}

#[test]
fn endpoint_and_resume_header_are_checked_before_transport_access() {
    for url in [
        "http://localhost/events",
        "https://user:pass@localhost/events",
        "https://localhost/events#fragment",
    ] {
        assert!(SseGrant::get(url, None).is_err());
    }
    assert!(SseGrant::get(URL, Some("7\r\nCookie: x")).is_err());
    assert!(SseGrant::post(URL, &[]).is_err());
    assert!(SseGrant::post(URL, &[0; 8193]).is_err());
    for url in ["https://other.test/events", "https://localhost:444/events"] {
        let mut h = replay(SseGrant::get(url, None).unwrap(), &[], false);
        assert_failure(
            run(SOURCE, &mut h.provider),
            "semaprax.network-service.v1",
            6,
        );
        let log = h.log.borrow();
        assert_eq!((log.connects, log.sends, log.reads), (0, 0, 0));
    }
}

#[test]
fn connecting_alone_never_sends_a_post() {
    let mut h = replay(SseGrant::post(URL, b"x").unwrap(), &[], false);
    let p = &mut h.provider;
    let _deadline = p.start_invocation();
    let conn = p.connect_tls("localhost", 443).unwrap();
    p.close(conn).unwrap();
    p.settle();
    let log = h.log.borrow();
    assert_eq!((log.sends, log.reads), (0, 0));
    assert_eq!(log.closes, log.connects);
}

#[test]
fn failed_post_is_never_retried() {
    let mut h = replay(SseGrant::post(URL, b"x").unwrap(), &[], false);
    h.log.borrow_mut().fail_write = true;
    assert_failure(run(SOURCE, &mut h.provider), "semaprax.network.v1", 5);
    h.assert_single_request();
    assert_eq!(h.log.borrow().reads, 0);
}

#[test]
fn cancellation_and_deadline_interrupt_a_partial_event() {
    let wire = format!("{HEAD}\r\ndata: unfinished");
    for cancel in [true, false] {
        let mut h = replay(
            SseGrant::get(URL, None).unwrap(),
            &[wire.as_bytes()],
            cancel,
        );
        assert_failure(run(SOURCE, &mut h.provider), "semaprax.network.v1", 5);
        let elapsed = h.clock.elapsed_nanos() / 1_000_000;
        if cancel {
            assert!(elapsed < 1000);
        } else {
            assert_eq!(elapsed, 1000);
        }
        h.assert_single_request();
    }
}

fn rejected(wire: &[u8], code: u32) {
    let mut h = replay(
        SseGrant::post(URL, b"example").unwrap(),
        &[wire, b""],
        false,
    );
    assert_failure(run(SOURCE, &mut h.provider), "semaprax.network.v1", code);
    h.assert_single_request();
}

#[test]
fn bad_status_redirect_media_utf8_and_framing_never_publish_or_replay_post() {
    for wire in [
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: https://localhost/events\r\nContent-Type: text/event-stream\r\n\r\ndata: x\n\n",
        "HTTP/1.1 503 Busy\r\nContent-Type: text/event-stream\r\n\r\ndata: x\n\n",
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\ndata: x\n\n",
        "HTTP/1.1 200 OK\r\n\r\ndata: x\n\n",
    ] {
        rejected(wire.as_bytes(),5);
    }
    for suffix in [
        "Transfer-Encoding: chunked\r\nContent-Length: 9\r\n\r\n9\r\ndata: x\n\n\r\n0\r\n\r\n",
        "Content-Length: 10\r\nContent-Length: 12\r\n\r\ndata: x\n\n",
        "Content-Length: 10\r\n\r\ndata: x",
        "Transfer-Encoding: chunked\r\n\r\ng\r\ndata: x\n\n",
        "Transfer-Encoding: chunked\r\n\r\n8\r\ndata: x",
    ] {
        rejected(format!("{HEAD}{suffix}").as_bytes(), 5);
    }
    rejected(&[HEAD.as_bytes(), b"\r\ndata: \xff\n\n"].concat(), 5);
}

#[test]
fn headers_lines_events_and_total_input_are_independently_bounded() {
    rejected(
        format!("{HEAD}X-Fill: {}\r\n\r\ndata: x\n\n", "x".repeat(8192)).as_bytes(),
        4,
    );
    rejected(
        format!("{HEAD}\r\ndata: {}\n\n", "x".repeat(8193)).as_bytes(),
        4,
    );
    let lines = format!("data: {}\n", "x".repeat(4096)).repeat(16);
    rejected(format!("{HEAD}\r\n{lines}\n").as_bytes(), 4);
    let comments = format!(":{}\n\n", "x".repeat(4093)).repeat(512);
    rejected(format!("{HEAD}\r\n{comments}data: x\n\n").as_bytes(), 4);
}

#[test]
fn start_marker_is_single_use_and_a_full_read_is_not_a_promise_of_another() {
    let mut prefix = format!("{HEAD}\r\n:");
    prefix.push_str(&"x".repeat(4096 - prefix.len()));
    let mut h = replay(
        SseGrant::post(URL, b"example").unwrap(),
        &[prefix.as_bytes()],
        false,
    );
    let p = &mut h.provider;
    let _deadline = p.start_invocation();
    let conn = p.connect_tls("localhost", 443).unwrap();
    assert_eq!(p.send(conn, &[1]), Ok(1));
    assert_eq!(p.wait(conn, 10), Ok(WaitState::Timeout));
    assert_eq!(h.log.borrow().reads, 1);
    assert_eq!(p.send(conn, &[1]), Err(NetworkFailure::AuthorityDenied));
    p.settle();
    h.assert_single_request();
}

#[test]
fn a_program_cannot_replace_the_granted_body_or_read_before_starting() {
    for receive in [false, true] {
        let mut h = replay(SseGrant::post(URL, b"example").unwrap(), &[], false);
        let p = &mut h.provider;
        let _deadline = p.start_invocation();
        let conn = p.connect_tls("localhost", 443).unwrap();
        if receive {
            assert_eq!(p.recv(conn, 1024), Err(NetworkFailure::AuthorityDenied));
        } else {
            assert_eq!(
                p.send(conn, b"override"),
                Err(NetworkFailure::AuthorityDenied)
            );
        }
        p.settle();
        let log = h.log.borrow();
        assert_eq!((log.sends, log.reads, log.closes), (0, 0, 1));
    }
}

#[path = "tls_readiness.rs"]
mod tls_readiness;
