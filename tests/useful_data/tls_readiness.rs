//! Readiness of real TLS sockets follows decrypted application bytes, for both
//! the connecting and the accepting provider role.
//!
//! Only the handshake needs a second thread. Afterwards each test drives the
//! peer itself, so it knows exactly which record bytes have been sent and never
//! sleeps to reach a state.

use std::io::Write as _;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use semaprax::network_provider::{
    DeadlinePolicy, NetworkFailure, NetworkProvider, ProviderConnection, TcpNetworkProvider,
    WaitState,
};

use super::tls_loopback::trusted_loopback_tls_configs;

/// Bounds operations that are expected to succeed.
const LIMIT: Duration = Duration::from_secs(10);
/// A caller timeout that must be cut short, by data or by the deadline.
const LONG_MS: u32 = 10_000;
/// A caller timeout that is expected to elapse.
const SHORT_MS: u32 = 60;
/// Far above `SHORT_MS` and far below `LONG_MS`, to tolerate a loaded host.
const PROMPT: Duration = Duration::from_secs(5);

/// Which side of TLS the provider under test takes.
#[derive(Clone, Copy, Debug)]
enum Role {
    Client,
    Server,
}

const ROLES: [Role; 2] = [Role::Client, Role::Server];

/// The far end, whose records the test cuts up by hand.
struct Peer {
    tls: rustls::Connection,
    socket: TcpStream,
}

impl Peer {
    fn handshake(mut tls: rustls::Connection, mut socket: TcpStream) -> Self {
        socket.set_nodelay(true).unwrap();
        socket.set_read_timeout(Some(LIMIT)).unwrap();
        socket.set_write_timeout(Some(LIMIT)).unwrap();
        while tls.is_handshaking() {
            tls.complete_io(&mut socket).unwrap();
        }
        let mut peer = Self { tls, socket };
        // A server's session tickets are on the wire before the test starts.
        let rest = peer.take_records();
        peer.deliver(&rest);
        peer
    }

    /// Every encrypted byte rustls has queued, without sending it.
    fn take_records(&mut self) -> Vec<u8> {
        let mut records = Vec::new();
        while self.tls.wants_write() {
            self.tls.write_tls(&mut records).unwrap();
        }
        records
    }

    /// Encrypt `bytes` as one application record, without sending it.
    fn record(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.tls.writer().write_all(bytes).unwrap();
        self.take_records()
    }

    fn key_update(&mut self) -> Vec<u8> {
        match &mut self.tls {
            rustls::Connection::Client(tls) => tls.refresh_traffic_keys(),
            rustls::Connection::Server(tls) => tls.refresh_traffic_keys(),
        }
        .unwrap();
        self.take_records()
    }

    fn close_notify(&mut self) -> Vec<u8> {
        self.tls.send_close_notify();
        self.take_records()
    }

    fn deliver(&mut self, bytes: &[u8]) {
        self.socket.write_all(bytes).unwrap();
    }
}

struct Pair {
    role: Role,
    provider: TcpNetworkProvider,
    connection: ProviderConnection,
    peer: Peer,
}

fn pair(role: Role) -> Pair {
    let (client, server) = trusted_loopback_tls_configs();
    let (client, server) = (Arc::new(client), Arc::new(server));
    let mut provider = TcpNetworkProvider::with_tls_configs(client.clone(), server.clone())
        .with_deadline_policy(DeadlinePolicy::new(LIMIT));
    let bound = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = bound.local_addr().unwrap().port();
    let (connection, peer) = match role {
        Role::Client => {
            let worker = std::thread::spawn(move || {
                let (socket, _) = bound.accept().unwrap();
                let tls = rustls::ServerConnection::new(server).unwrap();
                Peer::handshake(rustls::Connection::Server(tls), socket)
            });
            let connection = provider.connect_tls("localhost", port).unwrap();
            (connection, worker.join().unwrap())
        }
        Role::Server => {
            // The provider refuses port zero, so release a reserved one.
            drop(bound);
            let listener = provider.listen("127.0.0.1", port).unwrap();
            let worker = std::thread::spawn(move || {
                let socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
                let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
                let tls = rustls::ClientConnection::new(client, name).unwrap();
                Peer::handshake(rustls::Connection::Client(tls), socket)
            });
            let connection = provider.accept_tls(listener).unwrap();
            (connection, worker.join().unwrap())
        }
    };
    Pair {
        role,
        provider,
        connection,
        peer,
    }
}

impl Pair {
    /// Replace the budget once the handshake no longer depends on it.
    fn with_budget(mut self, budget: Duration) -> Self {
        self.provider = self
            .provider
            .with_deadline_policy(DeadlinePolicy::new(budget));
        self
    }

    fn wait(&mut self, timeout_ms: u32) -> Result<WaitState, NetworkFailure> {
        self.provider.wait(self.connection, timeout_ms)
    }

    /// Both a poll and repeated waits report `state` without delay.
    #[track_caller]
    fn assert_settled(&mut self, state: WaitState) {
        let started = Instant::now();
        for timeout_ms in [LONG_MS, 0, 0, LONG_MS, 0] {
            assert_eq!(self.wait(timeout_ms), Ok(state), "{:?}", self.role);
        }
        assert!(started.elapsed() < PROMPT, "{:?}", self.role);
    }

    /// No application byte is available: a poll says so, and a wait uses its
    /// own timeout rather than giving up early or running to the deadline.
    #[track_caller]
    fn assert_quiet(&mut self) {
        assert_eq!(self.wait(0), Ok(WaitState::Timeout), "{:?}", self.role);
        let started = Instant::now();
        let state = self.wait(SHORT_MS);
        let elapsed = started.elapsed();
        assert_eq!(state, Ok(WaitState::Timeout), "{:?}", self.role);
        let least = Duration::from_millis(u64::from(SHORT_MS / 2));
        assert!(
            (least..PROMPT).contains(&elapsed),
            "{:?}: {elapsed:?}",
            self.role
        );
        assert_eq!(self.wait(0), Ok(WaitState::Timeout), "{:?}", self.role);
    }

    #[track_caller]
    fn assert_receives(&mut self, max: usize, expected: &[u8]) {
        let received = self.provider.recv(self.connection, max);
        assert_eq!(received.as_deref(), Ok(expected), "{:?}", self.role);
    }
}

#[test]
fn a_pending_suffix_of_one_record_stays_readable_and_loses_no_byte() {
    for role in ROLES {
        let mut pair = pair(role);
        let record = pair.peer.record(b"abcdef");
        pair.peer.deliver(&record);
        // The peer stays open and sends nothing more, so everything after the
        // first receive comes from plaintext that rustls already holds.
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(1, b"a");
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(2, b"bc");
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(16, b"def");
        pair.assert_quiet();

        let record = pair.peer.record(b"next");
        pair.peer.deliver(&record);
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(16, b"next");
    }
}

#[test]
fn a_partial_record_times_out_until_its_last_byte_arrives() {
    for role in ROLES {
        let mut pair = pair(role);
        let record = pair.peer.record(b"whole");
        let last = record.len() - 1;
        // Inside the five-byte header, after it, and one byte short.
        let mut sent = 0;
        for end in [1, 5, last] {
            pair.peer.deliver(&record[sent..end]);
            sent = end;
            pair.assert_quiet();
        }
        pair.peer.deliver(&record[last..]);
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(16, b"whole");
        pair.assert_quiet();
    }
}

#[test]
fn pending_plaintext_wins_over_a_partial_record_behind_it() {
    for role in ROLES {
        let mut pair = pair(role);
        let mut bytes = pair.peer.record(b"first");
        let second = pair.peer.record(b"second");
        let (head, tail) = second.split_at(second.len() / 2);
        bytes.extend_from_slice(head);
        pair.peer.deliver(&bytes);
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(2, b"fi");
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(16, b"rst");
        pair.assert_quiet();
        pair.peer.deliver(tail);
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(16, b"second");
    }
}

#[test]
fn post_handshake_traffic_alone_is_not_readable() {
    for role in ROLES {
        let mut pair = pair(role);
        // As a client, the provider has unread session tickets at this point.
        pair.assert_quiet();
        let update = pair.peer.key_update();
        assert!(!update.is_empty());
        pair.peer.deliver(&update);
        pair.assert_quiet();
        // Data under the new keys still arrives, also behind another update.
        let mut bytes = pair.peer.key_update();
        bytes.extend(pair.peer.record(b"rekeyed"));
        pair.peer.deliver(&bytes);
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(16, b"rekeyed");
        pair.assert_quiet();
    }
}

#[test]
fn polling_alone_makes_progress_through_a_record() {
    for role in ROLES {
        let mut pair = pair(role);
        let record = pair.peer.record(b"polled");
        pair.peer.deliver(&record);
        let started = Instant::now();
        while pair.wait(0) != Ok(WaitState::Readable) {
            assert!(started.elapsed() < PROMPT, "{role:?}");
            std::thread::yield_now();
        }
        pair.assert_receives(16, b"polled");
    }
}

#[test]
fn the_invocation_deadline_caps_a_longer_wait_on_a_partial_record() {
    for role in ROLES {
        let mut pair = pair(role).with_budget(Duration::from_millis(100));
        let record = pair.peer.record(b"late");
        pair.peer.deliver(&record[..record.len() - 1]);
        pair.provider.start_invocation().unwrap();
        let started = Instant::now();
        assert_eq!(pair.wait(LONG_MS), Ok(WaitState::Timeout), "{role:?}");
        // The budget is shared, so a second wait does not get a new one.
        assert_eq!(pair.wait(LONG_MS), Ok(WaitState::Timeout), "{role:?}");
        assert!(started.elapsed() < PROMPT, "{role:?}");
    }
}

#[test]
fn a_receive_blocks_to_its_own_deadline_after_a_poll_and_then_resumes() {
    const BUDGET: Duration = Duration::from_millis(400);
    for role in ROLES {
        let mut pair = pair(role).with_budget(BUDGET);
        let record = pair.peer.record(b"resumed");
        let (head, tail) = record.split_at(record.len() / 2);
        pair.peer.deliver(head);
        // Neither a nonblocking socket nor the short wait's timeout may leak
        // into the receive: either would end it well before its budget.
        for timeout_ms in [0, SHORT_MS] {
            assert_eq!(pair.wait(timeout_ms), Ok(WaitState::Timeout), "{role:?}");
            let started = Instant::now();
            assert_eq!(
                pair.provider.recv(pair.connection, 16),
                Err(NetworkFailure::TransferFailed),
                "{role:?}"
            );
            assert!(started.elapsed() >= BUDGET / 2, "{role:?}");
        }
        let mut pair = pair.with_budget(LIMIT);
        pair.peer.deliver(tail);
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(16, b"resumed");
        // The other direction is unaffected by the earlier polls.
        assert_eq!(pair.provider.send(pair.connection, b"reply"), Ok(5));
    }
}

#[test]
fn an_authenticated_end_follows_the_last_byte() {
    for role in ROLES {
        let mut pair = pair(role);
        let mut bytes = pair.peer.record(b"bye");
        bytes.extend(pair.peer.close_notify());
        pair.peer.deliver(&bytes);
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(1, b"b");
        pair.assert_settled(WaitState::Readable);
        pair.assert_receives(16, b"ye");
        // The TCP connection is still open; only close_notify ends the stream.
        pair.assert_settled(WaitState::Closed);
        pair.assert_receives(16, b"");
    }
}

#[test]
fn a_truncated_stream_is_not_an_authenticated_end() {
    for role in ROLES {
        let mut pair = pair(role);
        let record = pair.peer.record(b"cut");
        pair.peer.deliver(&record[..record.len() - 1]);
        pair.peer.socket.shutdown(Shutdown::Write).unwrap();
        assert_ne!(pair.wait(LONG_MS), Ok(WaitState::Closed), "{role:?}");
        assert_eq!(
            pair.provider.recv(pair.connection, 16),
            Err(NetworkFailure::TransferFailed),
            "{role:?}"
        );
    }
}

/// An event-stream reader that receives only after a ready wait takes every
/// event out of a shared record, and stops without a speculative receive.
#[test]
fn a_bounded_event_reader_progresses_without_a_speculative_receive() {
    const EVENTS: &[u8] = b"data: one\n\ndata: two\n\ndata: three\n\n";
    for role in ROLES {
        let mut pair = pair(role);
        let record = pair.peer.record(EVENTS);
        pair.peer.deliver(&record);
        let started = Instant::now();
        let mut received = Vec::new();
        while received.len() < EVENTS.len() {
            assert_eq!(pair.wait(LONG_MS), Ok(WaitState::Readable), "{role:?}");
            let chunk = pair.provider.recv(pair.connection, 7).unwrap();
            assert!(!chunk.is_empty() && chunk.len() <= 7, "{role:?}");
            received.extend(chunk);
        }
        assert_eq!(received, EVENTS, "{role:?}");
        assert!(started.elapsed() < PROMPT, "{role:?}");
        pair.assert_quiet();
    }
}

#[test]
fn plain_tcp_readiness_is_unchanged() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut provider = TcpNetworkProvider::new().with_deadline_policy(DeadlinePolicy::new(LIMIT));
    // The backlog completes the connection before it is accepted.
    let connection = provider.connect("127.0.0.1", port).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    for timeout_ms in [0, SHORT_MS] {
        assert_eq!(
            provider.wait(connection, timeout_ms),
            Ok(WaitState::Timeout)
        );
    }
    peer.write_all(b"ab").unwrap();
    for expected in [b"a", b"b"] {
        for timeout_ms in [LONG_MS, 0] {
            assert_eq!(
                provider.wait(connection, timeout_ms),
                Ok(WaitState::Readable)
            );
        }
        assert_eq!(provider.recv(connection, 1), Ok(expected.to_vec()));
    }
    assert_eq!(provider.wait(connection, 0), Ok(WaitState::Timeout));
    drop(peer);
    for timeout_ms in [LONG_MS, 0] {
        assert_eq!(provider.wait(connection, timeout_ms), Ok(WaitState::Closed));
    }
}
