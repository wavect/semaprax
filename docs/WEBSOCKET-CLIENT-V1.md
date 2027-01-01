# WebSocket Client v1

Status: local focused integration tests. Library unit tests remain unverified.

The hosted interpreter passed the seven focused integration tests locally,
including two TLS connections to a loopback fixture. The separate library
unit tests remain unverified.

Audience: language users, host integrators and compiler contributors.

A checked program can exchange ordered text and binary messages with a granted
`wss` endpoint. There is no new syntax or operation. The host wraps its TLS
transport in `network_provider::websocket::WebSocketProvider` and passes it to
`hosted_interpreter::execute_network_command`.

## Host authority

```rust
let transport = TcpNetworkProvider::new(); // Mozilla roots
let grant = WebSocketGrant::new("wss://example.test/chat")?;
let cancelled = Arc::new(AtomicBool::new(false));
let mut provider =
    WebSocketProvider::new(transport, vec![grant], WebSocketLimits::default(), cancelled)?;
```

- A grant is one canonical `wss` URL: host, port, path and query. User
  information, fragments, IPv6 literals and `ws` are refused. Two grants cannot
  share a host and port.
- The program names only host and port. An endpoint without a grant fails with
  `AUTHORITY_DENIED` before name resolution or any transport call.
- The transport owns TLS policy. `TcpNetworkProvider` verifies the certificate
  and name; `with_tls_config` selects private roots. A custom transport must
  authenticate the server itself.
- The client sends no cookies, credentials, `Origin`, subprotocol or extension.
  It uses no proxy and follows no redirect.
- `net_connect`, listeners and HTTPS requests are denied through this provider.

A grant does not pin IP addresses or prevent DNS rebinding.

## Program operations

| Operation | Meaning |
| --- | --- |
| `net_tls_connect(host, port)` | TLS, then the WebSocket upgrade |
| `net_send(handle, message)` | one message |
| `net_recv(handle, max)` | one whole message, or empty bytes after the peer's close |
| `net_wait(handle, ms)` | `1` message available, `0` timeout, `2` ended |
| `net_close(handle)` | drops the connection without waiting |

The first byte of a message is its kind: `1` text, `2` binary, `8` close. The
payload follows. A close payload is empty, or a two-byte big-endian status code
and a UTF-8 reason. The provider answers pings and the peer's close itself.
For an orderly close, send a close message, receive until the close arrives,
then call `net_close`. To reconnect, call `net_tls_connect` again.

The module permits `network.connect`, `network.read`, `network.tls` and
`network.write`. The complete program is
[`client.spx`](../examples/websocket-client/client.spx).

## Limits

| Bound | Value |
| --- | ---: |
| data frame payload and message payload | 65,535 bytes each, or a lower host limit |
| connections per invocation, including reconnects | 8, or a lower host limit |
| decoded messages waiting per connection | 1 |
| ping, pong or close payload | 125 bytes |
| upgrade response head | 8,192 bytes |
| wire bytes per invocation, both directions | 2,097,152 |
| message bytes per invocation | 1,048,576 |
| time per invocation | the transport's deadline, at most 30 seconds |

The provider reads the socket only when no complete message is buffered, so a
slow program applies TCP backpressure. At most about 128 KiB of undecoded input
is held per connection, besides one waiting message and one partial message.

## Failures

Connect failures use `semaprax.network-service.v1`; the others use
`semaprax.network.v1`. A failure ends the program and discards its output.

| Code | Cause |
| ---: | --- |
| 1 | connection or upgrade failed, or cancelled before connecting |
| 4 | a limit above, or a message larger than `max` |
| 5 | invalid frame or message, lost connection, deadline or cancellation |
| 6 | no grant |
| 7 | TLS failed |

Status 5 after a send does not prove that the peer missed the message.
An invalid frame drops the connection without a close frame.

Setting the cancellation flag stops a wait for input within about 50 ms. It
does not interrupt name resolution, a TLS handshake, a blocked write or a
partly received TLS record. Those end at the deadline. Cancellation does not
stop computation between network operations.

## Targets

| Target | Behavior |
| --- | --- |
| Hosted interpreter with this provider | supported |
| `semaprax run` and other CLI routes | not connected |
| Native C11, Core Wasm, npm and Web | refuse `net_tls_connect` before emission |

Callbacks, compression, subprotocols, custom headers and automatic reconnect
are not supported. The program waits for messages; nothing runs in parallel.

## Tests

```sh
cargo test --locked -p semaprax --test useful_data -- websocket_authority::
cargo test --locked -p semaprax --test useful_data -- websocket_transport::
cargo test --locked --lib websocket
```

The tests run the example over loopback TLS and a scripted transport. They
cover ordering, fragmentation, ping, close, reconnect, denial, cancellation,
deadline, backpressure and invalid frames.
