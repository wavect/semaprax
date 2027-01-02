//! Fold large HTTPS bodies with bounded buffering, over scripted reads and a
//! loopback TLS server.
//!
//! The Rust fold checks the wire protocol independently. A native checked
//! command consumes the same body through its stdin stream.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::tls_loopback;

use semaprax::network_provider::https_body::{
    HttpsBodyGrant, HttpsBodyLimits, HttpsBodyProvider, HttpsBodyPull, MAX_HTTPS_BODY_BYTES,
    MAX_HTTPS_BODY_PULL_BYTES, MAX_HTTPS_BODY_WIRE_BYTES,
};
use semaprax::network_provider::{
    Deadline, DeadlinePolicy, MonotonicClock, NetworkFailure, NetworkProvider, ProviderConnection,
    ScriptedClock, TcpNetworkProvider, WaitState, MAX_OPERATION_DEADLINE,
};

const URL: &str = "https://localhost/data";
/// One undecoded read plus one unfinished head or trailer section.
const MAX_BUFFERED: usize = MAX_HTTPS_BODY_PULL_BYTES + 8_192;
const LARGE_BYTES: usize = 5 * 1_048_576 + 4_099;
const RECORDS: u64 = 130_000;
/// The total time of a scripted invocation.
const BUDGET: Duration = Duration::from_secs(10);

// ---- The host fold and its independent reference ----

#[derive(Clone, Copy, Debug)]
enum Job {
    /// Adler-32 of arbitrary bytes. No records are counted.
    Binary,
    /// Count `id,region,quantity` lines and add up the quantities.
    Feed,
}

#[derive(Debug, Eq, PartialEq)]
struct Summary {
    bytes: u64,
    records: u64,
    value: u64,
}

fn host_fold(
    job: Job,
    provider: &mut dyn NetworkProvider,
    port: u16,
) -> Result<Summary, NetworkFailure> {
    let _deadline = provider.start_invocation();
    let summary = fold_invocation(job, provider, port);
    provider.settle();
    summary
}

fn fold_invocation(
    job: Job,
    provider: &mut dyn NetworkProvider,
    port: u16,
) -> Result<Summary, NetworkFailure> {
    let connection = provider.connect_tls("localhost", port)?;
    assert_eq!(provider.send(connection, &[1])?, 1);
    let (mut bytes, mut records, mut total) = (0_u64, 0_u64, 0_u64);
    let (mut low, mut high, mut field) = (1_u64, 0_u64, 0_u64);
    loop {
        let chunk = provider.recv(connection, MAX_HTTPS_BODY_PULL_BYTES)?;
        if chunk.is_empty() {
            break;
        }
        assert!(chunk.len() <= MAX_HTTPS_BODY_PULL_BYTES);
        bytes += chunk.len() as u64;
        for byte in chunk {
            match (job, byte) {
                (Job::Binary, _) => {
                    low = (low + u64::from(byte)) % 65_521;
                    high = (high + low) % 65_521;
                }
                (Job::Feed, b'\n') => {
                    records += 1;
                    total += field;
                    field = 0;
                }
                (Job::Feed, b'0'..=b'9') => field = field * 10 + u64::from(byte - b'0'),
                (Job::Feed, _) => field = 0,
            }
        }
    }
    provider.close(connection)?;
    let value = match job {
        Job::Binary => (high << 16) | low,
        Job::Feed => total,
    };
    Ok(Summary {
        bytes,
        records,
        value,
    })
}

/// Adler-32 from its closed form over the whole body, sharing no code or
/// running state with the folds.
fn binary_reference(body: &[u8]) -> Summary {
    let length = body.len() as u64;
    let sum: u64 = body.iter().map(|byte| u64::from(*byte)).sum();
    let weighted: u64 = (1..=length)
        .rev()
        .zip(body)
        .map(|(weight, byte)| weight * u64::from(*byte))
        .sum();
    Summary {
        bytes: length,
        records: 0,
        value: (((length + weighted) % 65_521) << 16) | ((1 + sum) % 65_521),
    }
}

/// Every byte value, in an order that has no short period.
fn binary_body(length: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u8
        })
        .collect()
}

/// A feed and its summary, which is computed from the values before they are
/// written as text.
fn feed(records: u64) -> (Vec<u8>, Summary) {
    let mut body = Vec::new();
    let mut value = 0;
    for id in 0..records {
        let quantity = id * 7_919 % 10_007;
        value += quantity;
        writeln!(body, "{id},r{},{quantity}", id % 17).unwrap();
    }
    let bytes = body.len() as u64;
    let summary = Summary {
        bytes,
        records,
        value,
    };
    (body, summary)
}

#[test]
fn the_reference_matches_a_published_checksum() {
    assert_eq!(binary_reference(b"Wikipedia").value, 0x11e6_0398);
}

// ---- Responses and the scripted transport ----

#[derive(Clone, Copy, Debug)]
enum Framing {
    Length,
    Chunked,
}

const FRAMINGS: [Framing; 2] = [Framing::Length, Framing::Chunked];

/// The length is zero-padded, so every fixed-length head has the same size.
fn response(framing: Framing, body: &[u8]) -> Vec<u8> {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n";
    match framing {
        Framing::Length => {
            let head = format!("{head}Content-Length: {:08}\r\n\r\n", body.len());
            [head.as_bytes(), body].concat()
        }
        Framing::Chunked => {
            let mut wire = format!("{head}Transfer-Encoding: chunked\r\n\r\n").into_bytes();
            let mut rest = body;
            for size in [1, 7, 4_093, 16_384, 333].into_iter().cycle() {
                if rest.is_empty() {
                    break;
                }
                let (chunk, left) = rest.split_at(size.min(rest.len()));
                write!(wire, "{:x}\r\n", chunk.len()).unwrap();
                wire.extend_from_slice(chunk);
                wire.extend_from_slice(b"\r\n");
                rest = left;
            }
            wire.extend_from_slice(b"0\r\n\r\n");
            wire
        }
    }
}

enum Step {
    /// Bytes that are ready now. Empty bytes are the transport's end.
    Read(Vec<u8>),
    /// Silence before the next step.
    Delay(Duration),
}

fn reads(wire: &[u8], size: usize) -> Vec<Step> {
    wire.chunks(size)
        .map(|read| Step::Read(read.to_vec()))
        .collect()
}

#[derive(Default)]
struct Log {
    connects: usize,
    sends: usize,
    sent_bytes: usize,
    reads: usize,
    read_bytes: usize,
    closes: usize,
}

/// Plays its steps on a scripted clock. A finished script is a silent peer.
struct Script {
    steps: VecDeque<Step>,
    log: Rc<RefCell<Log>>,
    clock: Arc<ScriptedClock>,
    cancel_on_silence: Option<Arc<AtomicBool>>,
}

impl NetworkProvider for Script {
    fn start_invocation(&mut self) -> Option<Deadline> {
        Some(DeadlinePolicy::with_clock(BUDGET, self.clock.clone()).start())
    }

    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("cleartext transport")
    }

    fn connect_tls(&mut self, host: &str, port: u16) -> Result<ProviderConnection, NetworkFailure> {
        assert_eq!((host, port), ("localhost", 443));
        self.log.borrow_mut().connects += 1;
        Ok(CONNECTION)
    }

    fn send(&mut self, _: ProviderConnection, bytes: &[u8]) -> Result<usize, NetworkFailure> {
        let mut log = self.log.borrow_mut();
        log.sends += 1;
        log.sent_bytes += bytes.len();
        Ok(bytes.len())
    }

    fn recv(&mut self, _: ProviderConnection, max: usize) -> Result<Vec<u8>, NetworkFailure> {
        assert!((1..=MAX_HTTPS_BODY_PULL_BYTES).contains(&max));
        let Some(Step::Read(mut bytes)) = self.steps.pop_front() else {
            panic!("read while nothing was ready");
        };
        if bytes.len() > max {
            self.steps.push_front(Step::Read(bytes.split_off(max)));
        }
        let mut log = self.log.borrow_mut();
        log.reads += 1;
        log.read_bytes += bytes.len();
        Ok(bytes)
    }

    fn wait(&mut self, _: ProviderConnection, ms: u32) -> Result<WaitState, NetworkFailure> {
        let timeout = Duration::from_millis(ms.into());
        let waited = match self.steps.front_mut() {
            Some(Step::Read(_)) => return Ok(WaitState::Readable),
            Some(Step::Delay(left)) => {
                let waited = timeout.min(*left);
                *left -= waited;
                if left.is_zero() {
                    self.steps.pop_front();
                }
                waited
            }
            None => timeout,
        };
        self.clock.advance(waited);
        if let Some(cancelled) = &self.cancel_on_silence {
            cancelled.store(true, Ordering::SeqCst);
        }
        Ok(WaitState::Timeout)
    }

    fn close(&mut self, connection: ProviderConnection) -> Result<(), NetworkFailure> {
        assert_eq!(connection, CONNECTION);
        self.log.borrow_mut().closes += 1;
        Ok(())
    }

    fn settle(&mut self) {}
}

const CONNECTION: ProviderConnection = ProviderConnection::new(1);

struct Rig {
    provider: HttpsBodyProvider<Script>,
    log: Rc<RefCell<Log>>,
    clock: Arc<ScriptedClock>,
    cancelled: Arc<AtomicBool>,
}

fn rig(limits: HttpsBodyLimits, steps: Vec<Step>) -> Rig {
    rig_with(limits, steps, false)
}

fn rig_with(limits: HttpsBodyLimits, steps: Vec<Step>, cancel_on_silence: bool) -> Rig {
    let log = Rc::new(RefCell::new(Log::default()));
    let clock = Arc::new(ScriptedClock::new());
    let cancelled = Arc::new(AtomicBool::new(false));
    let transport = Script {
        steps: steps.into(),
        log: log.clone(),
        clock: clock.clone(),
        cancel_on_silence: cancel_on_silence.then(|| cancelled.clone()),
    };
    let grant = HttpsBodyGrant::get(URL, limits).unwrap();
    Rig {
        provider: HttpsBodyProvider::new(transport, grant, cancelled.clone()),
        log,
        clock,
        cancelled,
    }
}

impl Rig {
    fn elapsed(&self) -> Duration {
        Duration::from_nanos(u64::try_from(self.clock.elapsed_nanos()).unwrap())
    }

    /// Exactly one request went out and its connection was released once.
    #[track_caller]
    fn assert_released(&self) {
        let log = self.log.borrow();
        assert_eq!((log.connects, log.sends, log.closes), (1, 1, 1));
        assert_eq!(self.provider.stats().buffered_bytes, 0);
    }

    #[track_caller]
    fn assert_complete(&self, body_bytes: usize) {
        self.assert_released();
        let (stats, log) = (self.provider.stats(), self.log.borrow());
        assert!(stats.complete);
        assert_eq!(self.provider.failure(), None);
        assert_eq!(stats.body_bytes, body_bytes);
        assert_eq!(stats.wire_bytes, log.sent_bytes + log.read_bytes);
        assert!(stats.peak_buffered_bytes <= MAX_BUFFERED, "{stats:?}");
        // The framing ended the body. Nothing waited for the peer to close.
        assert_eq!(self.elapsed(), Duration::ZERO);
    }

    /// The first failure stays, nothing is complete, and nothing is retried.
    #[track_caller]
    fn assert_failed(&mut self, failure: NetworkFailure) {
        let reads = self.log.borrow().reads;
        assert_eq!(self.provider.failure(), Some(failure));
        assert_eq!(self.provider.pull(), Err(failure));
        assert_eq!(self.provider.wait(CONNECTION, 0), Err(failure));
        assert_eq!(self.provider.close(CONNECTION), Err(failure));
        assert_eq!(
            self.provider.connect_tls("localhost", 443),
            Err(failure),
            "a failed invocation must not reconnect"
        );
        assert!(!self.provider.stats().complete);
        assert_eq!(self.log.borrow().reads, reads);
        self.provider.settle();
        self.assert_released();
    }
}

#[track_caller]
fn chunk(pull: Result<HttpsBodyPull, NetworkFailure>) -> Vec<u8> {
    match pull {
        Ok(HttpsBodyPull::Chunk(bytes)) => {
            assert!((1..=MAX_HTTPS_BODY_PULL_BYTES).contains(&bytes.len()));
            bytes
        }
        other => panic!("expected body bytes, got {other:?}"),
    }
}

// ---- Scripted cases ----

#[test]
fn a_large_binary_body_folds_to_the_reference() {
    let body = binary_body(LARGE_BYTES);
    let expected = binary_reference(&body);
    for framing in FRAMINGS {
        let wire = response(framing, &body);
        {
            let mut rig = rig(HttpsBodyLimits::default(), reads(&wire, 4_096));
            let summary = host_fold(Job::Binary, &mut rig.provider, 443);
            assert_eq!(summary.as_ref(), Ok(&expected), "{framing:?}");
            rig.assert_complete(body.len());
        }
    }
}

#[test]
fn records_that_cross_reads_are_counted_once() {
    // At one byte per read every record crosses reads. At 4,096 the long feed
    // has records on both sides of read, pull and HTTP chunk boundaries.
    for (records, read) in [(300, 1), (300, 13), (RECORDS, 4_096)] {
        let (body, expected) = feed(records);
        for framing in FRAMINGS {
            let wire = response(framing, &body);
            {
                let mut rig = rig(HttpsBodyLimits::default(), reads(&wire, read));
                let summary = host_fold(Job::Feed, &mut rig.provider, 443);
                let case = format!("{framing:?} {records} by {read}");
                assert_eq!(summary.as_ref(), Ok(&expected), "{case}");
                rig.assert_complete(body.len());
            }
        }
    }
}

#[test]
fn peak_buffering_does_not_depend_on_the_response_length() {
    let mut peaks = Vec::new();
    for length in [0, 1, 4_096, 65_537, 1_048_576, 8 * 1_048_576] {
        let wire = response(Framing::Length, &vec![0xa5; length]);
        let mut rig = rig(HttpsBodyLimits::default(), reads(&wire, 4_096));
        rig.provider.open().unwrap();
        let mut received = 0;
        loop {
            match rig.provider.pull().unwrap() {
                HttpsBodyPull::Chunk(bytes) => received += bytes.len(),
                HttpsBodyPull::Complete => break,
            }
            assert!(rig.provider.stats().buffered_bytes <= MAX_BUFFERED);
        }
        rig.provider.settle();
        assert_eq!(received, length);
        rig.assert_complete(length);
        let peak = rig.provider.stats().peak_buffered_bytes;
        println!("https body: length={length} peak_buffered={peak}");
        if length >= 65_537 {
            peaks.push(peak);
        }
    }
    assert!(peaks[0] > 0);
    assert!(peaks.iter().all(|peak| *peak == peaks[0]), "{peaks:?}");
}

#[test]
fn a_slow_consumer_bounds_transport_reads() {
    let body = binary_body(1_048_576);
    let wire = response(Framing::Length, &body);
    let head = wire.len() - body.len();
    let mut rig = rig(HttpsBodyLimits::default(), reads(&wire, 4_096));
    rig.provider.open().unwrap();
    assert_eq!(rig.log.borrow().reads, 0);
    let mut received = Vec::new();
    while received.len() < 20_000 {
        let bytes = rig.provider.recv(CONNECTION, 16).unwrap();
        assert!((1..=16).contains(&bytes.len()));
        received.extend(bytes);
        // Time between receives neither reads ahead nor counts as idle.
        rig.clock.advance(Duration::from_millis(1));
        let log = rig.log.borrow();
        assert_eq!(log.reads, (head + received.len()).div_ceil(4_096));
        assert!(log.read_bytes - head - received.len() < 4_096);
    }
    assert!(body.starts_with(&received));
    rig.provider.settle();
    rig.assert_released();
}

#[test]
fn stopping_early_releases_the_connection_and_claims_no_completion() {
    let wire = response(Framing::Chunked, &binary_body(100_000));
    // A program stops with net_close. A consumer that fails only settles.
    for closes in [true, false] {
        let mut rig = rig(HttpsBodyLimits::default(), reads(&wire, 4_096));
        rig.provider.open().unwrap();
        let received = chunk(rig.provider.pull()).len();
        if closes {
            rig.provider.close(CONNECTION).unwrap();
            assert_eq!(rig.log.borrow().closes, 1);
        }
        rig.provider.settle();
        rig.provider.settle();
        rig.assert_released();
        let stats = rig.provider.stats();
        assert_eq!((stats.body_bytes, stats.complete), (received, false));
        assert_eq!(rig.log.borrow().reads, 1);
        assert_eq!(rig.provider.pull(), Err(NetworkFailure::UnknownHandle));
    }
}

#[test]
fn cancellation_wins_over_buffered_bytes_and_interrupts_silence() {
    let wire = response(Framing::Length, &[7; 1_000]);
    let mut buffered = rig(HttpsBodyLimits::default(), reads(&wire, 4_096));
    buffered.provider.open().unwrap();
    assert_eq!(buffered.provider.recv(CONNECTION, 1), Ok(vec![7]));
    buffered.cancelled.store(true, Ordering::SeqCst);
    assert_eq!(
        buffered.provider.pull(),
        Err(NetworkFailure::TransferFailed)
    );
    // Clearing the flag does not revive the invocation.
    buffered.cancelled.store(false, Ordering::SeqCst);
    buffered.assert_failed(NetworkFailure::TransferFailed);

    let partial = &wire[..wire.len() - 1];
    let mut silent = rig_with(HttpsBodyLimits::default(), reads(partial, 4_096), true);
    silent.provider.open().unwrap();
    assert_eq!(chunk(silent.provider.pull()).len(), 999);
    assert_eq!(silent.provider.pull(), Err(NetworkFailure::TransferFailed));
    assert!(silent.elapsed() <= Duration::from_millis(50));
    silent.assert_failed(NetworkFailure::TransferFailed);
}

#[test]
fn idle_and_total_time_are_independent_bounds() {
    let limits = HttpsBodyLimits {
        idle: Duration::from_millis(500),
        ..HttpsBodyLimits::default()
    };
    let wire = response(Framing::Length, &[7; 100]);
    let (head, body) = wire.split_at(wire.len() - 100);

    let mut idle = rig(limits, reads(&wire[..wire.len() - 1], 4_096));
    idle.provider.open().unwrap();
    assert_eq!(chunk(idle.provider.pull()).len(), 99);
    assert_eq!(idle.provider.pull(), Err(NetworkFailure::TransferFailed));
    let elapsed = idle.elapsed();
    assert!(
        (limits.idle..limits.idle * 2).contains(&elapsed),
        "{elapsed:?}"
    );
    idle.assert_failed(NetworkFailure::TransferFailed);

    // A byte every 300 ms is never idle, so only the total time stops it.
    let mut steps = reads(head, 4_096);
    for byte in body {
        steps.push(Step::Delay(Duration::from_millis(300)));
        steps.push(Step::Read(vec![*byte]));
    }
    let mut total = rig(limits, steps);
    total.provider.open().unwrap();
    for _ in 0..33 {
        assert_eq!(chunk(total.provider.pull()), b"\x07");
    }
    assert_eq!(total.provider.pull(), Err(NetworkFailure::TransferFailed));
    assert_eq!(total.elapsed(), BUDGET);
    total.assert_failed(NetworkFailure::TransferFailed);
}

#[test]
fn malformed_truncated_redirected_and_oversized_responses_never_complete() {
    use NetworkFailure::{CapacityExceeded, TransferFailed};
    let limits = HttpsBodyLimits {
        body_bytes: 16,
        ..HttpsBodyLimits::default()
    };
    let chunked = "200 OK\r\nTransfer-Encoding: chunked";
    let long_head = format!("200 OK\r\nX-Fill: {}", "x".repeat(8_192));
    let mut cases = vec![
        // Ambiguous or missing framing.
        (
            "200 OK\r\nContent-Length: 3\r\nTransfer-Encoding: chunked",
            "3\r\nabc\r\n0\r\n\r\n",
            TransferFailed,
        ),
        (
            "200 OK\r\nContent-Length: 3\r\nContent-Length: 3",
            "abc",
            TransferFailed,
        ),
        ("200 OK\r\nContent-Length: +3", "abc", TransferFailed),
        ("200 OK\r\nContent-Length: 3, 3", "abc", TransferFailed),
        (
            "200 OK\r\nTransfer-Encoding: gzip, chunked",
            "3\r\nabc\r\n0\r\n\r\n",
            TransferFailed,
        ),
        ("200 OK", "abc", TransferFailed),
        (
            "200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 3",
            "abc",
            TransferFailed,
        ),
        // Malformed chunks.
        (chunked, "g\r\nabc\r\n0\r\n\r\n", TransferFailed),
        (chunked, "3\r\nabcd\r\n0\r\n\r\n", TransferFailed),
        (chunked, "3\nabc\r\n0\r\n\r\n", TransferFailed),
        (
            chunked,
            "3\r\nabc\r\n0\r\nContent-Length: 3\r\n\r\n",
            TransferFailed,
        ),
        // Truncation, including after the last data byte.
        ("200 OK\r\nContent-Length: 4", "abc", TransferFailed),
        (chunked, "4\r\nabc", TransferFailed),
        (chunked, "3\r\nabc\r\n", TransferFailed),
        (chunked, "3\r\nabc\r\n0\r\n", TransferFailed),
        // Size limits, declared and received.
        (
            "200 OK\r\nContent-Length: 17",
            "aaaaaaaaaaaaaaaaa",
            CapacityExceeded,
        ),
        (
            chunked,
            "a\r\naaaaaaaaaa\r\n7\r\naaaaaaa\r\n0\r\n\r\n",
            CapacityExceeded,
        ),
        (long_head.as_str(), "", CapacityExceeded),
        // Any other status.
        (
            "206 Partial Content\r\nContent-Length: 3",
            "abc",
            TransferFailed,
        ),
        ("404 Not Found\r\nContent-Length: 3", "abc", TransferFailed),
    ];
    // The granted endpoint itself is not a permitted redirect target either.
    for redirect in [
        "301 Moved Permanently\r\nLocation: https://localhost/data\r\nContent-Length: 3",
        "302 Found\r\nLocation: https://other.test/\r\nContent-Length: 3",
        "307 Temporary Redirect\r\nLocation: /data\r\nContent-Length: 3",
        "308 Permanent Redirect\r\nLocation: /data\r\nContent-Length: 3",
    ] {
        cases.push((redirect, "abc", TransferFailed));
    }
    for (head, body, failure) in cases {
        let wire = format!("HTTP/1.1 {head}\r\n\r\n{body}");
        {
            let mut steps = reads(wire.as_bytes(), 4_096);
            steps.push(Step::Read(Vec::new()));
            let mut rig = rig(limits, steps);
            let summary = host_fold(Job::Binary, &mut rig.provider, 443);
            assert_eq!(summary, Err(failure), "{head:.80} / {body}");
            rig.assert_failed(failure);
        }
    }

    for framing in FRAMINGS {
        // A body of exactly the limit is whole.
        let wire = response(framing, &[7; 16]);
        let mut exact = rig(limits, reads(&wire, 4_096));
        let summary = host_fold(Job::Binary, &mut exact.provider, 443);
        assert_eq!(summary, Ok(binary_reference(&[7; 16])));
        exact.assert_complete(16);

        // Framing bytes count toward the wire limit.
        let wire = response(framing, &[7; 2_000]);
        let limits = HttpsBodyLimits {
            wire_bytes: 1_000,
            ..HttpsBodyLimits::default()
        };
        let mut over = rig(limits, reads(&wire, 100));
        let summary = host_fold(Job::Binary, &mut over.provider, 443);
        assert_eq!(summary, Err(CapacityExceeded), "{framing:?}");
        assert!(over.provider.stats().body_bytes < 1_000);
        over.assert_failed(CapacityExceeded);
    }
}

#[test]
fn a_grant_fixes_the_endpoint_the_request_and_bounded_limits() {
    let limits = HttpsBodyLimits::default();
    for url in [
        "http://localhost/data",
        "https://user:pass@localhost/data",
        "https://localhost/data#part",
        "https://localhost/a b",
    ] {
        assert!(HttpsBodyGrant::get(url, limits).is_err(), "{url}");
    }
    let with = |change: fn(&mut HttpsBodyLimits)| {
        let mut limits = limits;
        change(&mut limits);
        HttpsBodyGrant::get(URL, limits).err()
    };
    let refused = Some(NetworkFailure::CapacityExceeded);
    assert_eq!(with(|_| ()), None);
    assert_eq!(with(|l| l.body_bytes = 0), refused);
    assert_eq!(with(|l| l.body_bytes = MAX_HTTPS_BODY_BYTES + 1), refused);
    assert_eq!(with(|l| l.wire_bytes = 0), refused);
    assert_eq!(
        with(|l| l.wire_bytes = MAX_HTTPS_BODY_WIRE_BYTES + 1),
        refused
    );
    assert_eq!(with(|l| l.idle = Duration::ZERO), refused);
    assert_eq!(
        with(|l| l.idle = MAX_OPERATION_DEADLINE + Duration::from_millis(1)),
        refused
    );

    let denied = NetworkFailure::AuthorityDenied;
    for (host, port) in [("other.test", 443), ("localhost", 444)] {
        let mut rig = rig(limits, Vec::new());
        let _deadline = rig.provider.start_invocation();
        assert_eq!(rig.provider.connect_tls(host, port), Err(denied));
        // The refusal is sticky, even for the granted endpoint.
        assert_eq!(rig.provider.connect_tls("localhost", 443), Err(denied));
        rig.provider.settle();
        assert_eq!(rig.log.borrow().connects, 0);
    }
    for marker in [&b""[..], &[0], &[1, 1], b"GET / HTTP/1.1\r\n\r\n"] {
        let mut rig = rig(limits, Vec::new());
        let _deadline = rig.provider.start_invocation();
        let connection = rig.provider.connect_tls("localhost", 443).unwrap();
        assert_eq!(rig.provider.send(connection, marker), Err(denied));
        rig.provider.settle();
        let log = rig.log.borrow();
        assert_eq!((log.connects, log.sends, log.closes), (1, 0, 1));
    }
}

// ---- Loopback TLS ----

type ServerStream = rustls::StreamOwned<rustls::ServerConnection, TcpStream>;

struct Loopback {
    provider: HttpsBodyProvider<TcpNetworkProvider>,
    port: u16,
    cancelled: Arc<AtomicBool>,
    worker: JoinHandle<std::io::Result<()>>,
}

/// Accept one request, check it, and let `respond` own the stream.
fn loopback(
    respond: impl FnOnce(&mut ServerStream) -> std::io::Result<()> + Send + 'static,
) -> Loopback {
    let (client, server) = tls_loopback::trusted_loopback_tls_configs();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let worker = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(MAX_OPERATION_DEADLINE))
            .unwrap();
        socket
            .set_write_timeout(Some(MAX_OPERATION_DEADLINE))
            .unwrap();
        let connection = rustls::ServerConnection::new(Arc::new(server)).unwrap();
        let mut stream = rustls::StreamOwned::new(connection, socket);
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            assert!(request.len() < 8_192);
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        let request = String::from_utf8(request).unwrap().to_ascii_lowercase();
        assert!(request.starts_with("get /data http/1.1\r\n"));
        assert!(request.contains(&format!("\r\nhost: localhost:{port}\r\n")));
        assert!(!request.contains("authorization:") && !request.contains("cookie:"));
        respond(&mut stream)
    });
    let transport = TcpNetworkProvider::with_tls_config(Arc::new(client))
        .with_deadline_policy(DeadlinePolicy::new(MAX_OPERATION_DEADLINE));
    let url = format!("https://localhost:{port}/data");
    let grant = HttpsBodyGrant::get(&url, HttpsBodyLimits::default()).unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    Loopback {
        provider: HttpsBodyProvider::new(transport, grant, cancelled.clone()),
        port,
        cancelled,
        worker,
    }
}

/// Block until the client drops the connection.
fn await_close(stream: &mut ServerStream) {
    match stream.read(&mut [0]) {
        Ok(0) => {}
        Err(error) if !timed_out(&error) => {}
        other => panic!("expected the client to close, got {other:?}"),
    }
}

fn timed_out(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

#[test]
fn tls_streams_fold_to_the_reference_while_the_server_stays_open() {
    let body = binary_body(LARGE_BYTES);
    let (records, feed_summary) = feed(RECORDS);
    for (job, framing, body, expected) in [
        (
            Job::Binary,
            Framing::Length,
            &body,
            &binary_reference(&body),
        ),
        (Job::Feed, Framing::Chunked, &records, &feed_summary),
    ] {
        let wire = Arc::new(response(framing, body));
        {
            let wire = wire.clone();
            let mut peer = loopback(move |stream| {
                // Record boundaries that line up with no HTTP or feed unit.
                for part in wire.chunks(10_007) {
                    stream.write_all(part)?;
                }
                stream.flush()?;
                await_close(stream);
                Ok(())
            });
            let summary = host_fold(job, &mut peer.provider, peer.port);
            assert_eq!(summary.as_ref(), Ok(expected), "{job:?}");
            let stats = peer.provider.stats();
            assert!(stats.complete);
            assert_eq!(stats.body_bytes, body.len());
            assert!(stats.peak_buffered_bytes <= MAX_BUFFERED, "{stats:?}");
            println!("https body: tls {job:?} {stats:?}");
            peer.worker.join().unwrap().unwrap();
        }
    }
}

#[test]
fn a_stalled_consumer_stalls_the_tls_server_until_it_stops() {
    let written = Arc::new(AtomicUsize::new(0));
    let progress = written.clone();
    let mut peer = loopback(move |stream| {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {MAX_HTTPS_BODY_BYTES}\r\n\r\n"
        )?;
        loop {
            stream.write_all(&[0; 16_384])?;
            if progress.fetch_add(16_384, Ordering::SeqCst) >= MAX_HTTPS_BODY_BYTES {
                return Ok(());
            }
        }
    });
    peer.provider.open().unwrap();
    let received = chunk(peer.provider.pull()).len();
    // The server is stalled once it makes no progress for a while.
    let started = Instant::now();
    let (mut last, mut since) = (0, Instant::now());
    while last == 0 || since.elapsed() < Duration::from_millis(500) {
        assert!(started.elapsed() < Duration::from_secs(20), "no stall");
        std::thread::sleep(Duration::from_millis(10));
        let now = written.load(Ordering::SeqCst);
        if now != last {
            (last, since) = (now, Instant::now());
        }
    }
    println!("https body: tls server stalled after {last} bytes, {received} pulled");
    assert!(last < MAX_HTTPS_BODY_BYTES, "the server never stalled");
    let stats = peer.provider.stats();
    assert_eq!((stats.body_bytes, stats.complete), (received, false));
    assert!(stats.peak_buffered_bytes <= MAX_BUFFERED, "{stats:?}");

    peer.provider.settle();
    let error = peer.worker.join().unwrap().unwrap_err();
    assert!(!timed_out(&error), "{error:?}");
}

#[test]
fn a_tls_body_cut_short_fails_with_or_without_close_notify() {
    for authenticated in [true, false] {
        let mut peer = loopback(move |stream| {
            let wire = response(Framing::Length, &[7; 100]);
            stream.write_all(&wire[..wire.len() - 1])?;
            if authenticated {
                stream.conn.send_close_notify();
            }
            stream.flush()
        });
        peer.provider.open().unwrap();
        let failure = loop {
            match peer.provider.pull() {
                Ok(HttpsBodyPull::Chunk(_)) => {}
                Ok(HttpsBodyPull::Complete) => panic!("a truncated body completed"),
                Err(failure) => break failure,
            }
        };
        assert_eq!(failure, NetworkFailure::TransferFailed);
        assert_eq!(peer.provider.stats().body_bytes, 99);
        peer.provider.settle();
        assert_eq!(peer.provider.failure(), Some(failure));
        peer.worker.join().unwrap().unwrap();
    }
}

#[test]
fn cancellation_interrupts_a_silent_tls_peer() {
    let mut peer = loopback(|stream| {
        let wire = response(Framing::Length, &[7; 100]);
        stream.write_all(&wire[..wire.len() - 1])?;
        stream.flush()?;
        await_close(stream);
        Ok(())
    });
    peer.provider.open().unwrap();
    let mut received = 0;
    while received < 99 {
        received += chunk(peer.provider.pull()).len();
    }
    let cancelled = peer.cancelled.clone();
    let started = Instant::now();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        cancelled.store(true, Ordering::SeqCst);
    });
    assert_eq!(peer.provider.pull(), Err(NetworkFailure::TransferFailed));
    // Well before the ten-second idle limit, which fails the same way.
    assert!(started.elapsed() < Duration::from_secs(5));
    canceller.join().unwrap();
    // The failure itself released the connection, before settlement.
    peer.worker.join().unwrap().unwrap();
    peer.provider.settle();
}

// The native command gets only stdin. Publish its summary only after the
// provider has authenticated and finished the body, even if a partial input
// happens to parse as a valid feed.
fn checked_summary<P: NetworkProvider>(
    program: &std::path::Path,
    provider: &mut HttpsBodyProvider<P>,
) -> Result<String, NetworkFailure> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let received: Result<(), NetworkFailure> = (|| {
        provider.open()?;
        while let HttpsBodyPull::Chunk(bytes) = provider.pull()? {
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(&bytes)
                .map_err(|_| NetworkFailure::TransferFailed)?;
        }
        Ok(())
    })();
    provider.settle();
    let output = child.wait_with_output().unwrap();
    received?;
    assert!(provider.stats().complete);
    assert!(output.status.success());
    Ok(String::from_utf8(output.stdout).unwrap())
}

#[test]
fn checked_command_accepts_only_complete_tls_and_replayed_bodies() {
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let scratch = crate::temp_dir::TempDir::new_canonical("https-fold");
    let program = scratch.join(format!("fold{}", std::env::consts::EXE_SUFFIX));
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args([
            "build",
            "--manifest-path",
            "examples/https-fold/semaprax.toml",
            "--target",
            "native",
            "--output",
        ])
        .arg(&program)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    for (framing, body) in [
        (Framing::Length, binary_body(LARGE_BYTES)),
        (Framing::Chunked, feed(RECORDS).0),
    ] {
        let sum: u64 = body.iter().map(|&b| u64::from(b)).sum();
        let lines = body.iter().filter(|&&b| b == b'\n').count();
        let longest = body.split(|&b| b == b'\n').map(<[u8]>::len).max().unwrap();
        let expected = format!("{} {sum} {lines} {longest}\n", body.len());
        let wire = response(framing, &body);
        let mut offline = rig(HttpsBodyLimits::default(), reads(&wire, 4096));
        assert_eq!(
            checked_summary(&program, &mut offline.provider),
            Ok(expected.clone())
        );
        offline.assert_complete(body.len());
        let mut peer = loopback(move |stream| {
            for part in wire.chunks(10_007) {
                stream.write_all(part)?;
            }
            stream.flush()?;
            await_close(stream);
            Ok(())
        });
        let result = checked_summary(&program, &mut peer.provider);
        peer.worker.join().unwrap().unwrap();
        assert_eq!(result, Ok(expected));
        println!("native fold {framing:?} {:?}", peer.provider.stats());
    }
    let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n1,r,2\n";
    let mut steps = reads(wire, 3);
    steps.push(Step::Read(Vec::new()));
    let mut invalid = rig(HttpsBodyLimits::default(), steps);
    assert_eq!(
        checked_summary(&program, &mut invalid.provider),
        Err(NetworkFailure::TransferFailed)
    );
    invalid.assert_failed(NetworkFailure::TransferFailed);
}
