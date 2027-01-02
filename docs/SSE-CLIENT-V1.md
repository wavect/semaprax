# HTTPS event stream client v1

The [checked subscription](../examples/sse-client/client.spx) reads a single
server-sent event and closes while the response is still open. A Rust host
injects one exact HTTPS request into the hosted interpreter. No new syntax,
ambient credentials or implicit network grants are involved.

## Host configuration

```rust
use semaprax::network_provider::sse::{SseGrant, SseProvider};
use semaprax::network_provider::TcpNetworkProvider;
use std::sync::{Arc, atomic::AtomicBool};

let cancel = Arc::new(AtomicBool::new(false));
let request = SseGrant::get("https://example.org/updates", Some("6"))?;
let mut provider = SseProvider::new(TcpNetworkProvider::new(), request, cancel.clone());
```

Pass the provider to `hosted_interpreter::execute_network_command` with
entry `sse.client.run`. For a write, use
`SseGrant::post("https://example.org/updates", b"bounded request")`.
POST accepts 1–8,192 bytes as `application/octet-stream`. A GET can resume at
a host-approved Last-Event-ID of up to 256 printable ASCII bytes without
leading or trailing spaces. Empty means no resume header.

A grant fixes the canonical HTTPS URL, method and body. There is no userinfo,
fragment, proxy, cookie, credential, arbitrary header or redirect support.
Keep secrets out of URLs and event content. The host chooses the transport
and is responsible for DNS and destination policy. The default TCP transport
authenticates the server with Rustls and Mozilla roots. A host may install
private roots. Treat every received event as untrusted application data.

## Checked operations

1. `net_tls_connect` opens TLS only to the granted host and port.
2. `net_send` accepts a single start marker, the byte 1. This requires
   `network.write`. It sends the granted request once and returns 1.
   A program cannot supply headers or replace the body.
3. `net_wait` reports a complete event, timeout or stream end. `net_recv`
   returns a whole event as UTF-8 bytes with the event type, LF, last ID,
   LF and data. Split only at the first two LF bytes. A receive buffer too
   small for the event fails. An empty receive means end of stream.
4. `net_close` releases the connection immediately. An invocation permits
   one connection attempt. Failure and settlement release outstanding work.

HTTP/1.1 must return 200 and `text/event-stream`, optionally with UTF-8
charset. The reader accepts a single Content-Length, chunked framing or
a close-delimited body. It refuses ambiguous framing and compressed bodies.
CR, LF and CRLF end lines. One initial BOM is ignored, comments are skipped,
data lines join with LF, the default type is `message` and an empty ID resets
the inherited ID. IDs containing NUL are ignored. A blank line publishes only
an event with data. EOF discards an unfinished event. Invalid UTF-8 on a
complete line, premature fixed-length or chunked EOF, or a broken transport
fails the read. An earlier delivered event stays delivered.

There is no automatic retry, including on a server `retry` field. A host
can start a fresh GET with an accepted ID after processing an event.
A POST may have reached the server even when the response fails a size check
or the client cancels. No response error authorizes another POST.

## Limits and checks

The request and response together use at most 2 MiB of HTTP bytes. Reads
take up to 4,096 bytes. The decoder holds one event at a time, limits headers,
trailers and individual lines to 8,192 bytes each and bounds a delivered event
to 65,536 bytes including separators. TCP backpressure applies while the
consumer holds a pending event. Cancellation is cooperative. Readiness polls
use up to 50 ms each under the invocation deadline. A TLS handshake or write
already in progress can take the remaining transport deadline.

The [focused tests](../tests/useful_data/sse_transport.rs) use a private
loopback TLS server and an offline scripted transport. Replay injects the
same HTTP bytes at every split point and never opens a socket.

```sh
cargo test --locked -p semaprax --test useful_data sse_transport:: -- --test-threads=1
```

This provider is for an explicitly configured Rust host and checked
interpreter. The ordinary CLI does not grant subscriptions. Native C11,
Core Wasm and browser emission do not support this TLS adapter.
