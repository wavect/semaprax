# Bounded Network Services v1

Audience: language users, host integrators, and compiler contributors.

Status: implemented hosted-provider and language profile; **HOSTED GREEN** under
the [v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).

This protocol extends [Bounded Language Network I/O v1](BOUNDED-LANGUAGE-NETWORK-IO-V1.md)
without changing its six operations, fixture-v1 bytes, Project-v12 profile, or
native/Wasm admission. Five new compiler-owned operations are available only
through the explicitly injected hosted provider:

| Operation | Capability | Result |
| --- | --- | --- |
| `net_tls_connect(host, port)` | `network.tls` | authenticated TLS connection handle |
| `net_listen(host, port)` | `network.listen` | listener handle |
| `net_accept(listener)` | `network.accept` | accepted connection handle |
| `net_tls_accept(listener)` | `network.accept`, `network.tls` | TLS-authenticated accepted connection handle |
| `net_close_listener(listener)` | `network.listen` | zero |

Connection and listener handles occupy one invocation-wide dense 1–8 space in
the evaluator and are type-checked dynamically. All open streams and listeners
are released during settlement on success and failure.

`net_wait` also takes a listener handle here. It returns `1` when a peer can be
accepted at once and `0` after the timeout, and hands out no connection. It
needs `network.read`; `net_accept` still needs `network.accept`. Under TLS, `1`
means a TCP peer arrived, not that its handshake will succeed. A provider
implements `NetworkProvider::wait_listener`; the default refuses with
`AUTHORITY_DENIED`. Failures use the `semaprax.network.v1` domain of `net_wait`.

`TcpNetworkProvider` uses Rustls and Mozilla roots from `webpki-roots` for
outbound TLS 1.2/1.3. It authenticates the checked DNS name as the server name.
An explicit host can install private roots with `with_tls_config`. The provider
also supports bounded blocking TCP bind/accept and maps raw OS/TLS errors to
`TLS_FAILED`, `LISTEN_FAILED`, or `ACCEPT_FAILED`.

For TLS connections, `net_wait` checks the decrypted bytes already held by
Rustls. It processes partial records and post-handshake traffic within the
wait budget, leaving all application bytes for `net_recv`. A zero-time poll
attempts at most 16 nonblocking reads. An authenticated close is reported
after all buffered plaintext has been consumed. Truncation fails the transfer.
The [event stream client](SSE-CLIENT-V1.md) uses this behavior for bounded
reads without a speculative receive.

The TLS client and server lifecycles run under the same caller-selected
deadline as plain TCP, described in [Bounded Language
Network I/O v1](BOUNDED-LANGUAGE-NETWORK-IO-V1.md#the-invocation-deadline). All
stream operations of one service command share it, at most 30 seconds in total.
Only a host calling the provider directly gets a budget per operation. One budget covers name resolution, all candidate addresses and the entire
handshake. Each socket read or write uses a timeout recalculated from the
remaining budget. A peer cannot extend the operation by trickling handshake
bytes. `listen` resolves names against the same deadline before binding;
`accept` and `accept_tls` stop waiting at the deadline and issue no handle.

Fixture v2 preserves v1, adds `tls: true` to outbound and accepted connections,
and adds a bounded `listeners` array with ordered `accept` queues. npm/Web remain on
fixture v1 through Project v12; no browser receives raw sockets.
Fixture v3 is the additive ordered HTTPS replay carrier specified by
[HTTPS Client I/O v1](HTTPS-CLIENT-IO-V1.md); v1 and v2 reject its `https`
member rather than interpreting newer input.

The additive native-host API can install an explicit Rustls server policy and
call `accept_tls` on a listener; source programs reach it through
`net_tls_accept`. This authenticates the server certificate/key
chosen by the host and carries the resulting encrypted stream through the same
bounded provider lifecycle. The higher-level reusable HTTP/1.1 and HTTP/2
client is specified separately by [HTTPS Client Runtime v1](HTTPS-CLIENT-RUNTIME-V1.md).

Existing native and Wasm network profiles reject the new operations before
emission because their ABI remains v1. There is no cleartext TLS fallback,
implicit bind address, UDP, or
production-hosting claim.

Focused evidence:

```sh
cargo test --locked --lib network_provider::
cargo test --locked -p semaprax --test useful_data -- network_io_interpreter::hosted_service_profile_executes_tls_and_listen_fixtures --exact
cargo test --locked -p semaprax --test useful_data -- network_http_handler::
```

The admitted provider and source-operation release corpus is hosted green.
Historical local and loopback observations retain their original scope.
Hosted CI evidence is distinct from granting production network authority,
exposing raw browser sockets, or adding the new operations to frozen v1 target
ABIs. Broader service/runtime integration remains separate work.
