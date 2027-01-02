//! Bounded pulls of one binary HTTPS response body.
//!
//! [`HttpsBodyProvider`] performs one granted GET over an injected TLS
//! transport, using the same request state machine and HTTP framing as the
//! event client. Each pull returns 1 to 4,096 body bytes, and the transport is
//! read only when nothing is buffered. Nothing is redirected or retried.
//!
//! Pulled bytes are provisional. Only an empty receive, or
//! [`HttpsBodyPull::Complete`], says the framed body arrived whole.
//!
//! The provider serves two callers. A checked program uses `net_tls_connect`,
//! `net_send` of [1], `net_recv` and `net_close`. A Rust host calls
//! [`HttpsBodyProvider::open`] and [`HttpsBodyProvider::pull`], then
//! [`NetworkProvider::settle`] on every outcome.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use super::super::{
    Deadline, NetworkFailure, NetworkProvider, ProviderConnection, WaitState,
    MAX_OPERATION_DEADLINE,
};
use super::{Binary, SseGrant, SseProvider, READ_BYTES};

/// Largest pull.
pub const MAX_HTTPS_BODY_PULL_BYTES: usize = READ_BYTES;
/// Largest body limit a grant may select.
pub const MAX_HTTPS_BODY_BYTES: usize = 16 * 1_048_576;
/// Largest wire limit a grant may select. The excess over the body limit
/// leaves room for the request, head, chunk framing and trailers.
pub const MAX_HTTPS_BODY_WIRE_BYTES: usize = 32 * 1_048_576;

/// Limits of one request. The total time is the transport's invocation
/// deadline, not a field here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HttpsBodyLimits {
    /// Request and response bytes inside TLS, framing included.
    pub wire_bytes: usize,
    /// Body bytes without framing, both declared and received.
    pub body_bytes: usize,
    /// Longest wait on the transport without a new byte. Time the consumer
    /// spends between pulls does not count.
    pub idle: Duration,
}

impl Default for HttpsBodyLimits {
    fn default() -> Self {
        Self {
            wire_bytes: MAX_HTTPS_BODY_WIRE_BYTES,
            body_bytes: MAX_HTTPS_BODY_BYTES,
            idle: Duration::from_secs(10),
        }
    }
}

/// One exact GET and its limits. It has no `Debug`, because its URL may be
/// secret.
#[derive(Clone)]
pub struct HttpsBodyGrant(SseGrant);

impl HttpsBodyGrant {
    /// Grant one GET of a canonical `https://host[:port]/path[?query]` URL.
    /// Every limit must be positive and within its maximum. `idle` may be at
    /// most [`MAX_OPERATION_DEADLINE`].
    pub fn get(url: &str, limits: HttpsBodyLimits) -> Result<Self, NetworkFailure> {
        let HttpsBodyLimits {
            wire_bytes,
            body_bytes,
            idle,
        } = limits;
        if !(1..=MAX_HTTPS_BODY_WIRE_BYTES).contains(&wire_bytes)
            || !(1..=MAX_HTTPS_BODY_BYTES).contains(&body_bytes)
            || idle.is_zero()
            || idle > MAX_OPERATION_DEADLINE
        {
            return Err(NetworkFailure::CapacityExceeded);
        }
        let mut grant = SseGrant::build("GET", url, "*/*", "", "", &[])?;
        grant.wire_limit = wire_bytes;
        grant.binary = Some(Binary {
            body_limit: body_bytes as u64,
            idle,
        });
        Ok(Self(grant))
    }
}

/// One successful host pull.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HttpsBodyPull {
    /// 1 to 4,096 provisional body bytes.
    Chunk(Vec<u8>),
    /// The framed body ended. Every chunk before this is the whole body.
    Complete,
}

/// Counters of the current or last invocation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HttpsBodyStats {
    /// Request and response bytes charged to the wire limit.
    pub wire_bytes: usize,
    /// Body bytes delivered to the consumer.
    pub body_bytes: usize,
    /// HTTP bytes this provider holds now: undecoded input plus an unfinished
    /// head or trailer section. TLS and kernel buffers are not included.
    pub buffered_bytes: usize,
    /// The most `buffered_bytes` has been.
    pub peak_buffered_bytes: usize,
    /// Whether the consumer was told that the body ended.
    pub complete: bool,
}

/// A [`NetworkProvider`] that performs one granted GET per invocation.
///
/// The first failed or refused stream operation closes the connection, and
/// every later one reports that same failure until the next invocation.
///
/// `transport.connect_tls` must authenticate the server name, as
/// [`super::super::TcpNetworkProvider`] does under its Rustls policy.
pub struct HttpsBodyProvider<P> {
    client: SseProvider<P>,
    failure: Option<NetworkFailure>,
    delivered: usize,
    complete: bool,
}

impl<P: NetworkProvider> HttpsBodyProvider<P> {
    /// Wrap `transport`. Setting `cancelled` stops the invocation's network
    /// work.
    pub fn new(transport: P, grant: HttpsBodyGrant, cancelled: Arc<AtomicBool>) -> Self {
        Self {
            client: SseProvider::new(transport, grant.0, cancelled),
            failure: None,
            delivered: 0,
            complete: false,
        }
    }

    /// Start an invocation and send the granted request, for a Rust host that
    /// pulls directly. Do not combine it with a program invocation.
    pub fn open(&mut self) -> Result<(), NetworkFailure> {
        let _ = self.start_invocation();
        let host = self.client.grant.host.clone();
        let connection = self.connect_tls(&host, self.client.grant.port)?;
        self.send(connection, &[1]).map(|_| ())
    }

    /// Block for the next body bytes or the end of the body.
    pub fn pull(&mut self) -> Result<HttpsBodyPull, NetworkFailure> {
        self.live()?;
        let Some(stream) = &self.client.stream else {
            return self.record(Err(NetworkFailure::UnknownHandle));
        };
        let connection = stream.connection;
        let bytes = self.recv(connection, MAX_HTTPS_BODY_PULL_BYTES)?;
        Ok(if bytes.is_empty() {
            HttpsBodyPull::Complete
        } else {
            HttpsBodyPull::Chunk(bytes)
        })
    }

    /// The first failure of the current or last invocation.
    #[must_use]
    pub fn failure(&self) -> Option<NetworkFailure> {
        self.failure
    }

    /// Counters that stay readable after close, failure and settlement.
    #[must_use]
    pub fn stats(&self) -> HttpsBodyStats {
        HttpsBodyStats {
            wire_bytes: self.client.wire,
            body_bytes: self.delivered,
            buffered_bytes: self
                .client
                .stream
                .as_ref()
                .map_or(0, |stream| stream.input.len() + stream.decoder.held()),
            peak_buffered_bytes: self.client.peak,
            complete: self.complete,
        }
    }

    fn live(&self) -> Result<(), NetworkFailure> {
        self.failure.map_or(Ok(()), Err)
    }

    /// Keep the first failure and release the connection with it.
    fn record<T>(&mut self, result: Result<T, NetworkFailure>) -> Result<T, NetworkFailure> {
        if let Err(failure) = &result {
            self.failure.get_or_insert(*failure);
            self.release();
        }
        result
    }

    fn release(&mut self) {
        if let Some(stream) = self.client.stream.take() {
            let _ = self.client.transport.close(stream.connection);
        }
    }
}

impl<P: NetworkProvider> NetworkProvider for HttpsBodyProvider<P> {
    fn start_invocation(&mut self) -> Option<Deadline> {
        self.release();
        self.failure = None;
        self.delivered = 0;
        self.complete = false;
        self.client.start_invocation()
    }

    fn is_recorded_fixture(&self) -> bool {
        self.client.is_recorded_fixture()
    }

    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        self.live()?;
        self.record(Err(NetworkFailure::AuthorityDenied))
    }

    /// Connect to the granted host and port only, once per invocation.
    fn connect_tls(&mut self, host: &str, port: u16) -> Result<ProviderConnection, NetworkFailure> {
        self.live()?;
        let connected = self.client.connect_tls(host, port);
        self.record(connected)
    }

    /// Only a single start marker, the byte 1, sends the granted request.
    fn send(
        &mut self,
        connection: ProviderConnection,
        bytes: &[u8],
    ) -> Result<usize, NetworkFailure> {
        self.live()?;
        let sent = self.client.send(connection, bytes);
        self.record(sent)
    }

    /// At most `max` and 4,096 body bytes. Empty bytes mean the framed body
    /// ended, so a zero `max` is refused.
    fn recv(
        &mut self,
        connection: ProviderConnection,
        max: usize,
    ) -> Result<Vec<u8>, NetworkFailure> {
        self.live()?;
        let received = if max == 0 {
            Err(NetworkFailure::CapacityExceeded)
        } else {
            self.client.recv(connection, max)
        };
        let bytes = self.record(received)?;
        self.delivered += bytes.len();
        self.complete |= bytes.is_empty();
        Ok(bytes)
    }

    /// `Readable` means body bytes are buffered; `Closed` means the framed
    /// body ended.
    fn wait(
        &mut self,
        connection: ProviderConnection,
        timeout_ms: u32,
    ) -> Result<WaitState, NetworkFailure> {
        self.live()?;
        let state = self.client.wait(connection, timeout_ms);
        self.record(state)
    }

    /// Drop the connection at once, whether or not the body ended.
    fn close(&mut self, connection: ProviderConnection) -> Result<(), NetworkFailure> {
        self.live()?;
        let closed = self.client.close(connection);
        self.record(closed)
    }

    fn settle(&mut self) {
        self.release();
        self.client.settle();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::super::super::{DeadlinePolicy, ScriptedClock};
    use super::*;

    const URL: &str = "https://example.test/data?v=1";

    /// Replays reads. An exhausted script is a silent peer.
    struct Replay {
        reads: VecDeque<Vec<u8>>,
        clock: Arc<ScriptedClock>,
        sent: Vec<u8>,
        closes: usize,
    }

    impl NetworkProvider for Replay {
        fn start_invocation(&mut self) -> Option<Deadline> {
            let clock = self.clock.clone();
            Some(DeadlinePolicy::with_clock(Duration::from_secs(5), clock).start())
        }
        fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
            panic!("cleartext transport")
        }
        fn connect_tls(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
            Ok(ProviderConnection::new(1))
        }
        fn send(&mut self, _: ProviderConnection, bytes: &[u8]) -> Result<usize, NetworkFailure> {
            self.sent.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
            Ok(self.reads.pop_front().expect("read past the script"))
        }
        fn wait(&mut self, _: ProviderConnection, ms: u32) -> Result<WaitState, NetworkFailure> {
            if !self.reads.is_empty() {
                return Ok(WaitState::Readable);
            }
            self.clock.advance(Duration::from_millis(ms.into()));
            Ok(WaitState::Timeout)
        }
        fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
            self.closes += 1;
            Ok(())
        }
        fn settle(&mut self) {}
    }

    /// An empty read is a transport end of stream.
    fn provider(reads: &[&[u8]], limits: HttpsBodyLimits) -> HttpsBodyProvider<Replay> {
        let transport = Replay {
            reads: reads.iter().map(|read| read.to_vec()).collect(),
            clock: Arc::new(ScriptedClock::new()),
            sent: Vec::new(),
            closes: 0,
        };
        let grant = HttpsBodyGrant::get(URL, limits).unwrap();
        HttpsBodyProvider::new(transport, grant, Arc::default())
    }

    fn collect(provider: &mut HttpsBodyProvider<Replay>) -> Result<Vec<u8>, NetworkFailure> {
        provider.open()?;
        let mut body = Vec::new();
        while let HttpsBodyPull::Chunk(bytes) = provider.pull()? {
            assert!((1..=MAX_HTTPS_BODY_PULL_BYTES).contains(&bytes.len()));
            body.extend(bytes);
        }
        Ok(body)
    }

    #[test]
    fn every_split_of_a_chunked_binary_body_is_the_same_body() {
        let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;x=1\r\n\x00\xff\r\r\n2\r\n\n\x80\r\n0\r\nX-T: 1\r\n\r\n";
        for split in 1..wire.len() {
            let (a, b) = wire.split_at(split);
            let mut provider = provider(&[a, b], HttpsBodyLimits::default());
            assert_eq!(
                collect(&mut provider).unwrap(),
                b"\x00\xff\r\n\x80",
                "{split}"
            );
            let stats = provider.stats();
            assert!(stats.complete);
            assert_eq!((stats.body_bytes, stats.buffered_bytes), (5, 0));
            assert_eq!(
                provider.client.transport.sent,
                b"GET /data?v=1 HTTP/1.1\r\nHost: example.test\r\nAccept: */*\r\nAccept-Encoding: identity\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
            );
        }
    }

    #[test]
    fn refusals_release_the_connection_and_stay_first() {
        use NetworkFailure::{CapacityExceeded, TransferFailed};
        let limits = HttpsBodyLimits {
            body_bytes: 4,
            ..HttpsBodyLimits::default()
        };
        for (head, body, delivered, failure) in [
            ("200 OK\r\nContent-Length: 5", "", 0, CapacityExceeded),
            ("200 OK\r\nContent-Length: 4", "abc", 3, TransferFailed),
            ("200 OK\r\nX-Framing: none", "abc", 0, TransferFailed),
            (
                "302 Found\r\nLocation: /\r\nContent-Length: 0",
                "",
                0,
                TransferFailed,
            ),
            (
                "200 OK\r\nContent-Length: 3\r\nTransfer-Encoding: chunked",
                "abc",
                0,
                TransferFailed,
            ),
            (
                "200 OK\r\nTransfer-Encoding: chunked",
                "3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
                3,
                CapacityExceeded,
            ),
            (
                "200 OK\r\nTransfer-Encoding: chunked",
                "3\r\nabc\r\n",
                3,
                TransferFailed,
            ),
        ] {
            let wire = format!("HTTP/1.1 {head}\r\n\r\n{body}");
            let mut provider = provider(&[wire.as_bytes(), b""], limits);
            assert_eq!(collect(&mut provider), Err(failure), "{wire}");
            assert_eq!(provider.pull(), Err(failure));
            assert_eq!(
                provider.close(ProviderConnection::new(1)),
                Err(failure),
                "{wire}"
            );
            let stats = provider.stats();
            assert!(!stats.complete);
            assert_eq!((stats.body_bytes, stats.buffered_bytes), (delivered, 0));
            assert_eq!(provider.client.transport.closes, 1);
        }
    }

    #[test]
    fn idle_time_counts_waiting_but_not_a_slow_consumer() {
        let limits = HttpsBodyLimits {
            idle: Duration::from_millis(120),
            ..HttpsBodyLimits::default()
        };
        let head: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\na";
        let mut provider = provider(&[head, b"b"], limits);
        provider.open().unwrap();
        for byte in [b"a", b"b"] {
            assert_eq!(provider.pull(), Ok(HttpsBodyPull::Chunk(byte.to_vec())));
            let clock = provider.client.transport.clock.clone();
            clock.advance(Duration::from_secs(1));
        }
        let connection = ProviderConnection::new(1);
        assert_eq!(provider.wait(connection, 100), Ok(WaitState::Timeout));
        assert_eq!(provider.pull(), Err(NetworkFailure::TransferFailed));
        let deadline = provider.client.deadline.as_ref().unwrap();
        assert_eq!(deadline.remaining(), Some(Duration::from_millis(2_880)));
    }
}
