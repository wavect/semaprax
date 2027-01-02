//! Bounded HTTPS server-sent event client over an injected TLS transport.
//!
//! A host wraps its transport in [`SseProvider`] with one exact request grant.
//! A checked program then uses the ordinary `net_*` operations:
//! `net_send` of [1] starts the granted request, and each receive returns one
//! whole event as `type LF last-id LF data`. Nothing is redirected, retried or
//! reconnected. Cleartext connections, other sends, listeners and ordinary
//! HTTPS requests stay denied.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::{Deadline, NetworkFailure, NetworkProvider, ProviderConnection, WaitState};

pub mod body;
mod decode;

/// Largest request body of a POST grant.
pub const MAX_SSE_BODY_BYTES: usize = 8_192;
/// Largest `Last-Event-ID` a GET grant may resume from.
pub const MAX_SSE_LAST_ID_BYTES: usize = 256;
/// Request and response bytes in one invocation.
pub const MAX_SSE_WIRE_BYTES: usize = 2_097_152;

const EVENT_STREAM: &str = "text/event-stream";
const MAX_URL_BYTES: usize = 2_048;
/// Largest read, and so the most undecoded input ever held.
const READ_BYTES: usize = 4_096;
/// How often a blocked operation looks at the cancellation flag.
const POLL: Duration = Duration::from_millis(50);

/// One exact HTTPS request. It has no `Debug`, because its URL, event ID and
/// body may be secret.
#[derive(Clone)]
pub struct SseGrant {
    host: String,
    port: u16,
    last_id: String,
    request: Vec<u8>,
    /// Request and response bytes admitted in one invocation.
    wire_limit: usize,
    /// Set only by the binary body client in [`body`].
    binary: Option<Binary>,
}

/// What differs when the shared state machine delivers a binary body.
#[derive(Clone, Copy)]
struct Binary {
    body_limit: u64,
    /// Longest total wait on the transport between two reads.
    idle: Duration,
}

impl SseGrant {
    /// Grant one GET of a canonical `https://host[:port]/path[?query]` URL.
    /// `last_id` resumes after an event the host already processed. It is at
    /// most 256 printable ASCII bytes without surrounding spaces, which HTTP
    /// would strip. An empty ID sends no header.
    pub fn get(url: &str, last_id: Option<&str>) -> Result<Self, NetworkFailure> {
        let last_id = last_id.unwrap_or_default();
        if last_id.len() > MAX_SSE_LAST_ID_BYTES {
            return Err(NetworkFailure::CapacityExceeded);
        }
        if !last_id.bytes().all(|byte| (b' '..=b'~').contains(&byte)) || last_id.trim() != last_id {
            return Err(NetworkFailure::InvalidEndpoint);
        }
        let resume = if last_id.is_empty() {
            String::new()
        } else {
            format!("Last-Event-ID: {last_id}\r\n")
        };
        Self::build("GET", url, EVENT_STREAM, last_id, &resume, &[])
    }

    /// Grant one POST of 1 to 8,192 body bytes as `application/octet-stream`.
    pub fn post(url: &str, body: &[u8]) -> Result<Self, NetworkFailure> {
        if !(1..=MAX_SSE_BODY_BYTES).contains(&body.len()) {
            return Err(NetworkFailure::CapacityExceeded);
        }
        let headers = format!(
            "Content-Type: application/octet-stream\r\nContent-Length: {}\r\n",
            body.len()
        );
        Self::build("POST", url, EVENT_STREAM, "", &headers, body)
    }

    fn build(
        method: &str,
        url: &str,
        accept: &str,
        last_id: &str,
        headers: &str,
        body: &[u8],
    ) -> Result<Self, NetworkFailure> {
        let invalid = NetworkFailure::InvalidEndpoint;
        if url.len() > MAX_URL_BYTES || !url.bytes().all(|byte| (33..=126).contains(&byte)) {
            return Err(invalid);
        }
        let parsed = reqwest::Url::parse(url).map_err(|_| invalid)?;
        let host = parsed.host_str().ok_or(invalid)?;
        let port = parsed.port_or_known_default().ok_or(invalid)?;
        if parsed.scheme() != "https"
            || parsed.as_str() != url
            || crate::https_client::has_url_userinfo(url)
            || parsed.fragment().is_some()
            || port == 0
            || !host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
        {
            return Err(invalid);
        }
        let target = match parsed.query() {
            Some(query) => format!("{}?{query}", parsed.path()),
            None => parsed.path().to_owned(),
        };
        let authority = if port == 443 {
            host.to_owned()
        } else {
            format!("{host}:{port}")
        };
        let mut request = format!(
            "{method} {target} HTTP/1.1\r\nHost: {authority}\r\nAccept: {accept}\r\nAccept-Encoding: identity\r\nCache-Control: no-store\r\nConnection: close\r\n{headers}\r\n"
        )
        .into_bytes();
        request.extend_from_slice(body);
        Ok(Self {
            host: host.to_owned(),
            port,
            last_id: last_id.to_owned(),
            request,
            wire_limit: MAX_SSE_WIRE_BYTES,
            binary: None,
        })
    }
}

struct Stream {
    connection: ProviderConnection,
    decoder: decode::Decoder,
    /// Bytes read but not decoded. The transport is read only when this is
    /// empty and no event waits, so a slow program applies TCP backpressure.
    input: VecDeque<u8>,
    dispatched: bool,
    /// The single decoded event waiting for the program.
    ready: Option<Vec<u8>>,
    ended: bool,
    /// Time spent waiting on the transport since its last bytes. Kept only
    /// for a binary body, so a slow program never counts as an idle peer.
    waited: Duration,
}

impl Stream {
    /// Decode buffered input up to one event, or up to binary body bytes. True
    /// means either of those or the end of the response is available.
    fn pump(&mut self) -> Result<bool, NetworkFailure> {
        loop {
            if self.ready.is_some() {
                return Ok(true);
            }
            if self.ended || self.decoder.ended() {
                self.ended = true;
                self.input.clear();
                return Ok(true);
            }
            if self.decoder.at_body() {
                return Ok(!self.input.is_empty());
            }
            let Some(byte) = self.input.pop_front() else {
                return Ok(false);
            };
            self.ready = self.decoder.push(byte)?;
        }
    }
}

/// A [`NetworkProvider`] that performs one granted event-stream request per
/// invocation.
///
/// `transport.connect_tls` must authenticate the server name, as
/// [`super::TcpNetworkProvider`] does under its Rustls policy.
pub struct SseProvider<P> {
    transport: P,
    grant: SseGrant,
    cancelled: Arc<AtomicBool>,
    deadline: Option<Deadline>,
    stream: Option<Stream>,
    opened: bool,
    wire: usize,
    /// Most undecoded input plus head or trailer bytes held at once.
    peak: usize,
}

impl<P: NetworkProvider> SseProvider<P> {
    /// Wrap `transport`. Setting `cancelled` stops the invocation's network
    /// work.
    pub fn new(transport: P, grant: SseGrant, cancelled: Arc<AtomicBool>) -> Self {
        Self {
            transport,
            grant,
            cancelled,
            deadline: None,
            stream: None,
            opened: false,
            wire: 0,
            peak: 0,
        }
    }

    /// The time left, unless the invocation was cancelled, expired or never
    /// started.
    fn remaining(&self) -> Result<Duration, NetworkFailure> {
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(NetworkFailure::TransferFailed);
        }
        self.deadline
            .as_ref()
            .and_then(Deadline::remaining)
            .ok_or(NetworkFailure::TransferFailed)
    }

    fn charge(&mut self, count: usize) -> Result<(), NetworkFailure> {
        self.wire = self
            .wire
            .checked_add(count)
            .filter(|total| *total <= self.grant.wire_limit)
            .ok_or(NetworkFailure::CapacityExceeded)?;
        Ok(())
    }

    fn stream(&mut self, connection: ProviderConnection) -> Result<&mut Stream, NetworkFailure> {
        self.stream
            .as_mut()
            .filter(|stream| stream.connection == connection)
            .ok_or(NetworkFailure::UnknownHandle)
    }

    /// Send the whole granted request once. Any failure leaves delivery
    /// unknown, so it is always reported as a failed transfer.
    fn dispatch(&mut self, connection: ProviderConnection) -> Result<(), NetworkFailure> {
        self.remaining()?;
        self.charge(self.grant.request.len())?;
        match self.transport.send(connection, &self.grant.request) {
            Ok(count) if count == self.grant.request.len() => Ok(()),
            _ => Err(NetworkFailure::TransferFailed),
        }
    }

    /// Read once into the empty input buffer, or finish at the end of stream.
    fn fill(&mut self, connection: ProviderConnection) -> Result<(), NetworkFailure> {
        self.remaining()?;
        let bytes = self.transport.recv(connection, READ_BYTES)?;
        self.remaining()?;
        if bytes.len() > READ_BYTES {
            return Err(NetworkFailure::TransferFailed);
        }
        self.charge(bytes.len())?;
        let stream = self.stream(connection)?;
        if bytes.is_empty() {
            stream.decoder.eof()?;
            stream.ended = true;
        }
        stream.input = bytes.into();
        stream.waited = Duration::ZERO;
        // Decoding only moves these bytes or drops them, so the sum peaks here.
        let held = stream.input.len() + stream.decoder.held();
        self.peak = self.peak.max(held);
        Ok(())
    }

    /// Wait on the transport for at most `slice`. A binary body also fails
    /// once its waits since the last bytes reach the idle limit.
    fn wait_transport(
        &mut self,
        connection: ProviderConnection,
        slice: Duration,
    ) -> Result<WaitState, NetworkFailure> {
        let Some(Binary { idle, .. }) = self.grant.binary else {
            return self.transport.wait(connection, millis(slice));
        };
        let before = self.remaining()?;
        let left = idle.saturating_sub(self.stream(connection)?.waited);
        let state = self.transport.wait(connection, millis(slice.min(left)))?;
        let spent = before.saturating_sub(self.remaining()?);
        if state == WaitState::Timeout {
            let stream = self.stream(connection)?;
            stream.waited = stream.waited.saturating_add(spent);
            if stream.waited >= idle {
                return Err(NetworkFailure::TransferFailed);
            }
        }
        Ok(state)
    }

    fn receive(
        &mut self,
        connection: ProviderConnection,
        max: usize,
    ) -> Result<Vec<u8>, NetworkFailure> {
        loop {
            let slice = self.remaining()?.min(POLL);
            let stream = self.stream(connection)?;
            if !stream.dispatched {
                return Err(NetworkFailure::AuthorityDenied);
            }
            if stream.pump()? {
                if stream.decoder.at_body() {
                    return Ok(stream.decoder.take_body(&mut stream.input, max));
                }
                let event = stream.ready.take().unwrap_or_default();
                if event.len() > max {
                    return Err(NetworkFailure::CapacityExceeded);
                }
                return Ok(event);
            }
            if self.wait_transport(connection, slice)? != WaitState::Timeout {
                self.fill(connection)?;
            }
        }
    }

    fn poll(
        &mut self,
        connection: ProviderConnection,
        timeout: Duration,
    ) -> Result<WaitState, NetworkFailure> {
        let started = self.remaining()?;
        let mut read = false;
        loop {
            let left = timeout.saturating_sub(started.saturating_sub(self.remaining()?));
            let stream = self.stream(connection)?;
            if !stream.dispatched {
                return Err(NetworkFailure::AuthorityDenied);
            }
            if stream.pump()? {
                return Ok(if stream.ready.is_some() || stream.decoder.at_body() {
                    WaitState::Readable
                } else {
                    WaitState::Closed
                });
            }
            if read && left.is_zero() {
                return Ok(WaitState::Timeout);
            }
            if self.wait_transport(connection, left.min(POLL))? == WaitState::Timeout {
                if left <= POLL {
                    return Ok(WaitState::Timeout);
                }
                continue;
            }
            self.fill(connection)?;
            read = true;
        }
    }

    /// Drop the connection after any failure; it can never be resumed.
    fn settled<T>(
        &mut self,
        connection: ProviderConnection,
        result: Result<T, NetworkFailure>,
    ) -> Result<T, NetworkFailure> {
        if result.is_err() && self.stream(connection).is_ok() {
            self.stream = None;
            let _ = self.transport.close(connection);
        }
        result
    }
}

impl<P: NetworkProvider> NetworkProvider for SseProvider<P> {
    fn start_invocation(&mut self) -> Option<Deadline> {
        self.stream = None;
        self.opened = false;
        self.wire = 0;
        self.peak = 0;
        self.deadline = self.transport.start_invocation();
        self.deadline.clone()
    }

    fn is_recorded_fixture(&self) -> bool {
        self.transport.is_recorded_fixture()
    }

    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        Err(NetworkFailure::AuthorityDenied)
    }

    /// Connect only. The start marker requires network.write. An invocation gets one attempt,
    /// even when it fails, so a write is never repeated.
    fn connect_tls(&mut self, host: &str, port: u16) -> Result<ProviderConnection, NetworkFailure> {
        if self.grant.host != host || self.grant.port != port {
            return Err(NetworkFailure::AuthorityDenied);
        }
        self.remaining()?;
        if self.opened {
            return Err(NetworkFailure::CapacityExceeded);
        }
        self.opened = true;
        let connection = self.transport.connect_tls(host, port)?;
        if let Err(failure) = self.remaining() {
            let _ = self.transport.close(connection);
            return Err(failure);
        }
        self.stream = Some(Stream {
            connection,
            decoder: match self.grant.binary {
                Some(binary) => decode::Decoder::binary(binary.body_limit),
                None => decode::Decoder::new(&self.grant.last_id),
            },
            input: VecDeque::new(),
            dispatched: false,
            ready: None,
            ended: false,
            waited: Duration::ZERO,
        });
        Ok(connection)
    }

    /// Only a single start marker can dispatch the host-selected request.
    fn send(
        &mut self,
        connection: ProviderConnection,
        bytes: &[u8],
    ) -> Result<usize, NetworkFailure> {
        let stream = self.stream(connection)?;
        if bytes != [1] || stream.dispatched {
            return self.settled(connection, Err(NetworkFailure::AuthorityDenied));
        }
        stream.dispatched = true;
        let sent = self.dispatch(connection).map(|()| 1);
        self.settled(connection, sent)
    }

    /// One whole event, or empty bytes after the response ended. An event
    /// larger than `max` fails and drops the connection.
    fn recv(
        &mut self,
        connection: ProviderConnection,
        max: usize,
    ) -> Result<Vec<u8>, NetworkFailure> {
        let received = self.receive(connection, max);
        self.settled(connection, received)
    }

    fn wait(
        &mut self,
        connection: ProviderConnection,
        timeout_ms: u32,
    ) -> Result<WaitState, NetworkFailure> {
        let state = self.poll(connection, Duration::from_millis(u64::from(timeout_ms)));
        self.settled(connection, state)
    }

    /// Drop the connection at once, whether or not the response ended.
    fn close(&mut self, connection: ProviderConnection) -> Result<(), NetworkFailure> {
        self.stream(connection)?;
        self.stream = None;
        self.transport.close(connection)
    }

    fn settle(&mut self) {
        self.stream = None;
        self.deadline = None;
        self.transport.settle();
    }
}

fn millis(slice: Duration) -> u32 {
    u32::try_from(slice.as_nanos().div_ceil(1_000_000)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_fix_the_exact_request() {
        let get = SseGrant::get("https://example.test:8443/events?v=1", Some("41")).unwrap();
        assert_eq!((get.host.as_str(), get.port), ("example.test", 8443));
        assert_eq!(
            String::from_utf8(get.request).unwrap(),
            "GET /events?v=1 HTTP/1.1\r\nHost: example.test:8443\r\nAccept: text/event-stream\r\nAccept-Encoding: identity\r\nCache-Control: no-store\r\nConnection: close\r\nLast-Event-ID: 41\r\n\r\n"
        );
        let post = SseGrant::post("https://example.test/events", b"a\r\nb").unwrap();
        assert_eq!(
            String::from_utf8(post.request).unwrap(),
            "POST /events HTTP/1.1\r\nHost: example.test\r\nAccept: text/event-stream\r\nAccept-Encoding: identity\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Type: application/octet-stream\r\nContent-Length: 4\r\n\r\na\r\nb"
        );
    }

    #[test]
    fn grants_refuse_noncanonical_urls_and_unsafe_ids() {
        for url in [
            "http://example.test/",
            "wss://example.test/",
            "https://example.test",
            "https://example.test:443/",
            "https://example.test:0/",
            "https://EXAMPLE.test/",
            "https://user:pass@example.test/",
            "https://@example.test/",
            "https://example.test/#part",
            "https://[::1]/",
            "https://example.test/a b",
            "https://example.test/\r\nX: y",
        ] {
            assert!(SseGrant::get(url, None).is_err(), "{url}");
            assert!(SseGrant::post(url, b"x").is_err(), "{url}");
        }
        let url = "https://example.test/";
        for id in ["a\r\nX: y", "a\0", "a\tb", "\u{7f}", "\u{e9}", " a", "a "] {
            assert!(SseGrant::get(url, Some(id)).is_err(), "{id:?}");
        }
        assert!(SseGrant::get(url, Some(&"i".repeat(256))).is_ok());
        assert!(SseGrant::get(url, Some(&"i".repeat(257))).is_err());
        assert!(SseGrant::post(url, b"").is_err());
        assert!(SseGrant::post(url, &[0; 8_192]).is_ok());
        assert!(SseGrant::post(url, &[0; 8_193]).is_err());
    }
}
