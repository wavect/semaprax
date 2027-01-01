//! Bounded WSS client over an explicitly injected TLS transport.
//!
//! A host wraps its transport in [`WebSocketProvider`] with exact endpoint
//! grants. Checked programs then use the ordinary `net_*` operations, and each
//! send or receive carries one whole message: a kind byte (1 text, 2 binary,
//! 8 close) followed by the payload. Cleartext connections, listeners and
//! HTTPS requests stay denied. See `docs/WEBSOCKET-CLIENT-V1.md`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::{Deadline, NetworkFailure, NetworkProvider, ProviderConnection, WaitState};

/// Largest message payload; the kind byte completes one 65,536-byte receive.
pub const MAX_WEBSOCKET_MESSAGE_BYTES: usize = 65_535;
/// Largest number of connections, including reconnects, in one invocation.
pub const MAX_WEBSOCKET_CONNECTIONS: usize = 8;
/// Handshake, framing and payload bytes, both ways, in one invocation.
pub const MAX_WEBSOCKET_WIRE_BYTES: usize = 2_097_152;

const MAX_URL_BYTES: usize = 2_048;
const MAX_HEAD_BYTES: usize = 8_192;
const READ_BYTES: usize = 65_536;
/// How often a blocked operation looks at the cancellation flag.
const POLL: Duration = Duration::from_millis(50);

const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// One exact `wss` endpoint. It has no `Debug`, because a query may be secret.
#[derive(Clone)]
pub struct WebSocketGrant {
    host: String,
    port: u16,
    target: String,
}

impl WebSocketGrant {
    /// Admit one canonical `wss://host[:port]/path[?query]` URL.
    pub fn new(url: &str) -> Result<Self, NetworkFailure> {
        let invalid = NetworkFailure::InvalidEndpoint;
        if url.len() > MAX_URL_BYTES || !url.bytes().all(|byte| (33..=126).contains(&byte)) {
            return Err(invalid);
        }
        let parsed = reqwest::Url::parse(url).map_err(|_| invalid)?;
        let host = parsed.host_str().ok_or(invalid)?;
        if parsed.scheme() != "wss"
            || parsed.as_str() != url
            || crate::https_client::has_url_userinfo(url)
            || parsed.fragment().is_some()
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
        Ok(Self {
            host: host.to_owned(),
            port: parsed.port_or_known_default().ok_or(invalid)?,
            target,
        })
    }
}

/// Host-selected bounds, each at most the module maximum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebSocketLimits {
    pub max_frame_bytes: usize,
    pub max_message_bytes: usize,
    pub max_connections: usize,
}

impl Default for WebSocketLimits {
    fn default() -> Self {
        Self {
            max_frame_bytes: MAX_WEBSOCKET_MESSAGE_BYTES,
            max_message_bytes: MAX_WEBSOCKET_MESSAGE_BYTES,
            max_connections: MAX_WEBSOCKET_CONNECTIONS,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    Open,
    CloseSent,
    Closed,
}

#[derive(Debug, Eq, PartialEq)]
enum Event {
    NeedMore,
    Message(Vec<u8>),
    Ping(Vec<u8>),
    Close(Vec<u8>),
}

struct Peer {
    /// Bytes read but not decoded. The socket is read only when no complete
    /// message is available, so a slow program applies TCP backpressure.
    buffer: Vec<u8>,
    /// The kind byte and payload of a fragmented message; empty when none.
    partial: Vec<u8>,
    /// The single decoded message waiting for the program.
    ready: Option<Vec<u8>>,
    state: State,
}

impl Peer {
    fn new(buffer: Vec<u8>) -> Self {
        Self {
            buffer,
            partial: Vec::new(),
            ready: None,
            state: State::Open,
        }
    }

    /// Decode one frame. Lengths are refused before the payload is buffered.
    fn decode(&mut self, limits: WebSocketLimits) -> Result<Event, NetworkFailure> {
        let invalid = NetworkFailure::TransferFailed;
        loop {
            let [first, second, ..] = self.buffer[..] else {
                return Ok(Event::NeedMore);
            };
            let (fin, opcode, short) = (first & 0x80 != 0, first & 0x0f, second & 0x7f);
            // No extension is negotiated, and a server never masks.
            if first & 0x70 != 0 || second & 0x80 != 0 {
                return Err(invalid);
            }
            match opcode {
                CONTINUATION if self.partial.is_empty() => return Err(invalid),
                TEXT | BINARY if !self.partial.is_empty() => return Err(invalid),
                CONTINUATION | TEXT | BINARY => {}
                CLOSE | PING | PONG if fin && short <= 125 => {}
                _ => return Err(invalid),
            }
            let (header, length) = match short {
                126 => {
                    let [_, _, high, low, ..] = self.buffer[..] else {
                        return Ok(Event::NeedMore);
                    };
                    let length = usize::from(u16::from_be_bytes([high, low]));
                    if length < 126 {
                        return Err(invalid);
                    }
                    (4, length)
                }
                // Every valid 64-bit length is above the admitted maximum.
                127 => return Err(NetworkFailure::CapacityExceeded),
                short => (2, usize::from(short)),
            };
            let collected = self.partial.len().saturating_sub(1);
            if opcode < CLOSE
                && (length > limits.max_frame_bytes
                    || collected + length > limits.max_message_bytes)
            {
                return Err(NetworkFailure::CapacityExceeded);
            }
            if self.buffer.len() < header + length {
                return Ok(Event::NeedMore);
            }
            let payload = self.buffer[header..header + length].to_vec();
            self.buffer.drain(..header + length);
            match opcode {
                PONG => continue,
                PING => return Ok(Event::Ping(payload)),
                CLOSE if close_is_valid(&payload) => return Ok(Event::Close(payload)),
                CLOSE => return Err(invalid),
                _ => {}
            }
            if opcode != CONTINUATION {
                self.partial.push(opcode);
            }
            self.partial.extend_from_slice(&payload);
            if fin {
                let message = std::mem::take(&mut self.partial);
                if message[0] == TEXT && std::str::from_utf8(&message[1..]).is_err() {
                    return Err(invalid);
                }
                return Ok(Event::Message(message));
            }
        }
    }
}

/// An empty payload, or a transmittable status code and a UTF-8 reason.
fn close_is_valid(payload: &[u8]) -> bool {
    match payload {
        [] => true,
        [high, low, reason @ ..] => {
            matches!(
                u16::from_be_bytes([*high, *low]),
                1000..=1003 | 1007..=1014 | 3000..=4999
            ) && payload.len() <= 125
                && std::str::from_utf8(reason).is_ok()
        }
        _ => false,
    }
}

/// A [`NetworkProvider`] that speaks only bounded WSS to granted endpoints.
///
/// `transport.connect_tls` must authenticate the server name, as
/// [`super::TcpNetworkProvider`] does under its Rustls policy.
pub struct WebSocketProvider<P> {
    transport: P,
    grants: Vec<WebSocketGrant>,
    limits: WebSocketLimits,
    cancelled: Arc<AtomicBool>,
    deadline: Option<Deadline>,
    peers: BTreeMap<u64, Peer>,
    opened: usize,
    wire: usize,
}

impl<P: NetworkProvider> WebSocketProvider<P> {
    /// Wrap `transport`. An empty grant list is valid and denies every
    /// connection. Setting `cancelled` stops the invocation's network work.
    pub fn new(
        transport: P,
        grants: Vec<WebSocketGrant>,
        limits: WebSocketLimits,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Self, NetworkFailure> {
        let duplicate = grants.iter().enumerate().any(|(index, grant)| {
            grants[..index]
                .iter()
                .any(|other| other.host == grant.host && other.port == grant.port)
        });
        if duplicate
            || grants.len() > MAX_WEBSOCKET_CONNECTIONS
            || !(1..=MAX_WEBSOCKET_MESSAGE_BYTES).contains(&limits.max_frame_bytes)
            || !(1..=MAX_WEBSOCKET_MESSAGE_BYTES).contains(&limits.max_message_bytes)
            || !(1..=MAX_WEBSOCKET_CONNECTIONS).contains(&limits.max_connections)
        {
            return Err(NetworkFailure::CapacityExceeded);
        }
        Ok(Self {
            transport,
            grants,
            limits,
            cancelled,
            deadline: None,
            peers: BTreeMap::new(),
            opened: 0,
            wire: 0,
        })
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
            .filter(|total| *total <= MAX_WEBSOCKET_WIRE_BYTES)
            .ok_or(NetworkFailure::CapacityExceeded)?;
        Ok(())
    }

    fn write_all(
        &mut self,
        connection: ProviderConnection,
        bytes: &[u8],
    ) -> Result<(), NetworkFailure> {
        self.remaining()?;
        self.charge(bytes.len())?;
        if self.transport.send(connection, bytes)? != bytes.len() {
            return Err(NetworkFailure::TransferFailed);
        }
        Ok(())
    }

    /// Write one masked client frame.
    fn write_frame(
        &mut self,
        connection: ProviderConnection,
        fin: bool,
        opcode: u8,
        payload: &[u8],
    ) -> Result<(), NetworkFailure> {
        let mut mask = [0u8; 4];
        getrandom::fill(&mut mask).map_err(|_| NetworkFailure::TransferFailed)?;
        let mut frame = Vec::with_capacity(payload.len() + 8);
        frame.push(if fin { 0x80 | opcode } else { opcode });
        if payload.len() < 126 {
            frame.push(0x80 | payload.len() as u8);
        } else {
            let length =
                u16::try_from(payload.len()).map_err(|_| NetworkFailure::CapacityExceeded)?;
            frame.push(0x80 | 126);
            frame.extend_from_slice(&length.to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        frame.extend(payload.iter().zip(mask.iter().cycle()).map(|(a, b)| a ^ b));
        self.write_all(connection, &frame)
    }

    /// Read once, looking at the cancellation flag while the socket is idle.
    /// An end of stream here is abnormal: a close frame must come first.
    fn read_some(&mut self, connection: ProviderConnection) -> Result<Vec<u8>, NetworkFailure> {
        loop {
            let slice = self.remaining()?.min(POLL);
            if self.transport.wait(connection, millis(slice))? != WaitState::Timeout {
                break;
            }
        }
        let bytes = self.transport.recv(connection, READ_BYTES)?;
        if bytes.is_empty() {
            return Err(NetworkFailure::TransferFailed);
        }
        self.charge(bytes.len())?;
        Ok(bytes)
    }

    fn handshake(
        &mut self,
        connection: ProviderConnection,
        grant: &WebSocketGrant,
    ) -> Result<Vec<u8>, NetworkFailure> {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| NetworkFailure::ConnectFailed)?;
        let key = base64(&nonce);
        let authority = if grant.port == 443 {
            grant.host.clone()
        } else {
            format!("{}:{}", grant.host, grant.port)
        };
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {authority}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            grant.target
        );
        self.write_all(connection, request.as_bytes())?;
        let mut received = Vec::new();
        loop {
            received.extend(self.read_some(connection)?);
            let end = received.windows(4).position(|window| window == b"\r\n\r\n");
            if end.unwrap_or(received.len()) > MAX_HEAD_BYTES {
                return Err(NetworkFailure::CapacityExceeded);
            }
            if let Some(end) = end {
                if !response_is_valid(&received[..end], &accept_key(&key)) {
                    return Err(NetworkFailure::ConnectFailed);
                }
                return Ok(received.split_off(end + 4));
            }
        }
    }

    /// Decode buffered frames. True means a message or the end is available.
    fn pump(&mut self, connection: ProviderConnection) -> Result<bool, NetworkFailure> {
        loop {
            let limits = self.limits;
            let peer = self.peer(connection)?;
            if peer.ready.is_some() || peer.state == State::Closed {
                return Ok(true);
            }
            let open = peer.state == State::Open;
            match peer.decode(limits)? {
                Event::NeedMore => return Ok(false),
                Event::Message(message) => peer.ready = Some(message),
                Event::Ping(payload) if open => {
                    self.write_frame(connection, true, PONG, &payload)?;
                }
                Event::Ping(_) => {}
                Event::Close(payload) => {
                    peer.state = State::Closed;
                    peer.buffer.clear();
                    peer.partial.clear();
                    let mut message = vec![CLOSE];
                    message.extend_from_slice(&payload);
                    peer.ready = Some(message);
                    if open {
                        // The peer may already be gone; its close still counts.
                        let _ = self.write_frame(connection, true, CLOSE, &payload);
                    }
                }
            }
        }
    }

    fn peer(&mut self, connection: ProviderConnection) -> Result<&mut Peer, NetworkFailure> {
        self.peers
            .get_mut(&connection.token())
            .ok_or(NetworkFailure::UnknownHandle)
    }

    fn receive(&mut self, connection: ProviderConnection) -> Result<(), NetworkFailure> {
        self.remaining()?;
        while !self.pump(connection)? {
            let bytes = self.read_some(connection)?;
            self.peer(connection)?.buffer.extend(bytes);
        }
        Ok(())
    }

    fn poll(
        &mut self,
        connection: ProviderConnection,
        timeout: Duration,
    ) -> Result<WaitState, NetworkFailure> {
        let started = self.remaining()?;
        let mut read = false;
        loop {
            if self.pump(connection)? {
                let ended = self.peer(connection)?.ready.is_none();
                return Ok(if ended {
                    WaitState::Closed
                } else {
                    WaitState::Readable
                });
            }
            let left = timeout.saturating_sub(started.saturating_sub(self.remaining()?));
            if read && left.is_zero() {
                return Ok(WaitState::Timeout);
            }
            let slice = left.min(POLL);
            match self.transport.wait(connection, millis(slice))? {
                WaitState::Timeout if left <= POLL => return Ok(WaitState::Timeout),
                WaitState::Timeout => {}
                WaitState::Closed => return Ok(WaitState::Closed),
                WaitState::Readable => {
                    self.remaining()?;
                    let bytes = self.transport.recv(connection, READ_BYTES)?;
                    if bytes.is_empty() {
                        return Err(NetworkFailure::TransferFailed);
                    }
                    self.charge(bytes.len())?;
                    self.peer(connection)?.buffer.extend(bytes);
                    read = true;
                }
            }
        }
    }

    fn transmit(
        &mut self,
        connection: ProviderConnection,
        message: &[u8],
    ) -> Result<(), NetworkFailure> {
        self.remaining()?;
        if self.peer(connection)?.state != State::Open {
            return Err(NetworkFailure::TransferFailed);
        }
        let (&kind, payload) = message
            .split_first()
            .ok_or(NetworkFailure::TransferFailed)?;
        match kind {
            TEXT if std::str::from_utf8(payload).is_err() => {
                return Err(NetworkFailure::TransferFailed)
            }
            TEXT | BINARY if payload.len() > self.limits.max_message_bytes => {
                return Err(NetworkFailure::CapacityExceeded)
            }
            TEXT | BINARY => {}
            CLOSE if close_is_valid(payload) => {
                self.write_frame(connection, true, CLOSE, payload)?;
                self.peer(connection)?.state = State::CloseSent;
                return Ok(());
            }
            _ => return Err(NetworkFailure::TransferFailed),
        }
        let (mut opcode, mut rest) = (kind, payload);
        loop {
            let (frame, next) = rest.split_at(rest.len().min(self.limits.max_frame_bytes));
            self.write_frame(connection, next.is_empty(), opcode, frame)?;
            if next.is_empty() {
                return Ok(());
            }
            (opcode, rest) = (CONTINUATION, next);
        }
    }

    /// Drop the connection after any failure; it can never be resumed.
    fn settled<T>(
        &mut self,
        connection: ProviderConnection,
        result: Result<T, NetworkFailure>,
    ) -> Result<T, NetworkFailure> {
        if result.is_err() && self.peers.remove(&connection.token()).is_some() {
            let _ = self.transport.close(connection);
        }
        result
    }
}

impl<P: NetworkProvider> NetworkProvider for WebSocketProvider<P> {
    fn start_invocation(&mut self) -> Option<Deadline> {
        self.opened = 0;
        self.wire = 0;
        self.deadline = self.transport.start_invocation();
        self.deadline.clone()
    }

    fn is_recorded_fixture(&self) -> bool {
        self.transport.is_recorded_fixture()
    }

    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        Err(NetworkFailure::AuthorityDenied)
    }

    fn connect_tls(&mut self, host: &str, port: u16) -> Result<ProviderConnection, NetworkFailure> {
        let grant = self
            .grants
            .iter()
            .find(|grant| grant.host == host && grant.port == port)
            .cloned()
            .ok_or(NetworkFailure::AuthorityDenied)?;
        self.remaining()
            .map_err(|_| NetworkFailure::ConnectFailed)?;
        if self.opened >= self.limits.max_connections {
            return Err(NetworkFailure::CapacityExceeded);
        }
        self.opened += 1;
        let connection = self.transport.connect_tls(host, port)?;
        match self.handshake(connection, &grant) {
            Ok(buffer) => {
                self.peers.insert(connection.token(), Peer::new(buffer));
                Ok(connection)
            }
            Err(failure) => {
                let _ = self.transport.close(connection);
                Err(match failure {
                    NetworkFailure::CapacityExceeded => failure,
                    _ => NetworkFailure::ConnectFailed,
                })
            }
        }
    }

    fn send(
        &mut self,
        connection: ProviderConnection,
        bytes: &[u8],
    ) -> Result<usize, NetworkFailure> {
        let sent = self.transmit(connection, bytes);
        self.settled(connection, sent)?;
        Ok(bytes.len())
    }

    /// One whole message, or empty bytes after the peer's close was delivered.
    fn recv(
        &mut self,
        connection: ProviderConnection,
        max: usize,
    ) -> Result<Vec<u8>, NetworkFailure> {
        let received = self.receive(connection);
        self.settled(connection, received)?;
        let ready = &mut self.peer(connection)?.ready;
        if ready.as_ref().is_some_and(|message| message.len() > max) {
            return Err(NetworkFailure::CapacityExceeded);
        }
        Ok(ready.take().unwrap_or_default())
    }

    fn wait(
        &mut self,
        connection: ProviderConnection,
        timeout_ms: u32,
    ) -> Result<WaitState, NetworkFailure> {
        let state = self.poll(connection, Duration::from_millis(u64::from(timeout_ms)));
        self.settled(connection, state)
    }

    /// Release the transport without waiting. A program that wants a closing
    /// handshake sends a close message first.
    fn close(&mut self, connection: ProviderConnection) -> Result<(), NetworkFailure> {
        self.peers
            .remove(&connection.token())
            .ok_or(NetworkFailure::UnknownHandle)?;
        self.transport.close(connection)
    }

    fn settle(&mut self) {
        self.peers.clear();
        self.deadline = None;
        self.transport.settle();
    }
}

fn millis(slice: Duration) -> u32 {
    u32::try_from(slice.as_nanos().div_ceil(1_000_000)).unwrap_or(u32::MAX)
}

/// A strict RFC 6455 upgrade response without extensions or a subprotocol.
fn response_is_valid(head: &[u8], accept: &str) -> bool {
    let Ok(head) = std::str::from_utf8(head) else {
        return false;
    };
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap_or_default();
    if status != "HTTP/1.1 101" && !status.starts_with("HTTP/1.1 101 ") {
        return false;
    }
    let (mut upgrade, mut connection, mut accepted) = (0, 0, 0);
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return false;
        };
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
            || value
                .bytes()
                .any(|byte| byte.is_ascii_control() && byte != b'\t')
        {
            return false;
        }
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "upgrade" if value.eq_ignore_ascii_case("websocket") => upgrade += 1,
            "connection" => {
                connection += value
                    .split(',')
                    .filter(|token| token.trim().eq_ignore_ascii_case("upgrade"))
                    .count();
            }
            "sec-websocket-accept" if value == accept => accepted += 1,
            "upgrade"
            | "sec-websocket-accept"
            | "sec-websocket-extensions"
            | "sec-websocket-protocol" => return false,
            _ => {}
        }
    }
    upgrade == 1 && connection == 1 && accepted == 1
}

/// The `Sec-WebSocket-Accept` value RFC 6455 derives from a client key.
#[path = "websocket/accept.rs"]
mod accept;
use accept::{accept_key, base64};

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(wire: &[u8], limits: WebSocketLimits) -> Result<Event, NetworkFailure> {
        Peer::new(wire.to_vec()).decode(limits)
    }

    #[test]
    fn upgrade_response_is_strict() {
        // The RFC 6455 section 1.3 example.
        let accept = accept_key("dGhlIHNhbXBsZSBub25jZQ==");
        assert_eq!(accept, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        let good = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Accept: {accept}");
        assert!(response_is_valid(good.as_bytes(), &accept));
        for bad in [
            good.replace("101", "200"),
            good.replace("websocket", "h2c"),
            good.replace("keep-alive, Upgrade", "close"),
            good.replace(&accept, "AAAA"),
            format!("{good}\r\nSec-WebSocket-Accept: {accept}"),
            format!("{good}\r\nSec-WebSocket-Extensions: permessage-deflate"),
            format!("{good}\r\nSec-WebSocket-Protocol: chat"),
            format!("{good}\r\n folded: value"),
        ] {
            assert!(!response_is_valid(bad.as_bytes(), &accept), "{bad}");
        }
    }

    #[test]
    fn invalid_and_oversized_frames_are_refused() {
        let limits = WebSocketLimits {
            max_frame_bytes: 4,
            max_message_bytes: 6,
            max_connections: 1,
        };
        for wire in [
            &[0x81, 0x80, 0, 0, 0, 0][..],   // masked server frame
            &[0xc1, 0],                      // reserved bit
            &[0x83, 0],                      // reserved opcode
            &[0x80, 0],                      // continuation without a message
            &[0x01, 1, b'a', 0x81, 1, b'b'], // new message inside another
            &[0x09, 0],                      // fragmented ping
            &[0x89, 126, 0, 126],            // oversized ping
            &[0x82, 126, 0, 5],              // length not minimally encoded
            &[0x81, 1, 0xff],                // text that is not UTF-8
            &[0x88, 1, 3],                   // half a close code
            &[0x88, 2, 3, 237],              // reserved close code 1005
        ] {
            let result = decode(wire, limits);
            assert_eq!(result, Err(NetworkFailure::TransferFailed), "{wire:?}");
        }
        for wire in [
            &[0x82, 5][..],                       // frame limit
            &[0x02, 4, 1, 2, 3, 4, 0x80, 3],      // message limit
            &[0x82, 127, 0, 0, 0, 0, 0, 1, 0, 0], // 64-bit length
        ] {
            let result = decode(wire, limits);
            assert_eq!(result, Err(NetworkFailure::CapacityExceeded), "{wire:?}");
        }
        // A UTF-8 sequence may be split across fragments.
        let split = decode(&[0x01, 1, 0xc3, 0x80, 1, 0xa9], limits);
        assert_eq!(split, Ok(Event::Message(vec![TEXT, 0xc3, 0xa9])));
    }

    #[test]
    fn grants_admit_only_canonical_wss_urls() {
        assert!(WebSocketGrant::new("wss://example.test/chat?v=1").is_ok());
        for url in [
            "ws://example.test/",
            "https://example.test/",
            "wss://example.test",
            "wss://example.test:443/",
            "wss://EXAMPLE.test/",
            "wss://user:pass@example.test/",
            "wss://example.test/#part",
            "wss://[::1]/",
            "wss://example.test/a b",
        ] {
            assert!(WebSocketGrant::new(url).is_err(), "{url}");
        }
    }
}
