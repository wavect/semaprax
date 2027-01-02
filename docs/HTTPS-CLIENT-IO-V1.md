# HTTPS Client I/O v1

Status: implemented bounded source/provider, C11, Core-Wasm and npm fixture profiles;
**HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Node/Chromium and explicit provider limits are unchanged.

Audience: language users, host integrators, compiler contributors, and reviewers.

HTTPS Client I/O v1 adds one compiler-owned source operation:

```semaprax
https_get(url: borrow Slice<u8>, max: usize) -> own Bytes
```

The calling module and function must declare `network.http`. The URL must be
non-empty UTF-8 without NUL, at most 2,048 bytes, and use the `https` scheme.
`max` is positive and at most 65,536 bytes. The operation publishes no partial
result: redirects, protocol negotiation, headers, and the complete body must
fit before the owned result becomes visible.

Source checking and resolved validation charge each GET, POST, redirect GET
or public GET as one owned byte allocation with a conservative 65,536-byte
payload, even when the caller requests a smaller response. Inspect
`portable_indexed_byte_data.capacity_summaries` in the semantic graph for
the allocation count and payload total. A path containing only these
allocations admits up to 32 calls. The runtime still enforces the caller's
smaller limit.

The operation returns deterministic HTTP/1.1-shaped bytes that existing
`std.http` parsers accept. The `x-semaprax-http-version` header records the
negotiated version: `0.9`, `1.0`, `1.1`, `2`, or `3`. The response removes
hop-by-hop framing, regenerates `content-length` from the collected body, and
uses lowercase header names sorted by `(name, value)`.

The injected provider controls transport and its authority.
`TcpNetworkProvider` keeps one reusable client. It uses Mozilla roots and
hostname validation, disables ambient proxy discovery, negotiates HTTP/1.1 or
HTTP/2, follows at most ten redirects, and keeps at most eight idle connections
per origin. An interpreter without an injected provider cannot perform network I/O.

## Single-file GET

Pair `network.http` with [`network.http.recorded`](DETERMINISTIC-PROVIDERS-V1.md)
to require a fixture even when the operator grants the host.

A file with `permit { network.http }` and a zero-argument `main` returning
`i64` can call `https_get` under an explicit host grant. The function that
calls it must declare `uses { network.http }`. The return value of `main`
is the process exit status. The only other permitted effects are
`process.stdout.write` and `process.stderr.write`.

```sh
semaprax run fetch.spx --allow-https example.test --https-fixture reply.json
semaprax run fetch.spx --native --allow-https example.test --https-fixture reply.json
```

A test can supply this `reply.json` for one read of `https://example.test/data`.

```json
{"schema":"semaprax.network-fixture.v3","connections":[],"https":[{"url":"https://example.test/data","response":"HTTP/1.1 200 semaprax\r\ncontent-length: 2\r\n\r\nok"}]}
```

With a fixture the CLI dispatches only to the fixture queue. Omitting
`--https-fixture` selects live HTTPS. Repeat `--allow-https HOST[:PORT]` up
to eight times. Each grant names one exact ASCII host and port (default 443).
The client uses the parsed URL it authorized, verifies TLS, ignores proxies,
and disables redirects and retries. All 3xx responses are refused, including
a redirect to another allowed host. Userinfo, fragments and wildcard grants
are refused. A host grant does not pin IP addresses or prevent DNS rebinding.
The per-invocation response budget is 1 MiB. Before each GET the CLI validates
the requested maximum, then caps it at the remaining budget. If no bytes
remain, the CLI refuses the GET before contacting the host or reading a
fixture entry. A fixture response that exceeds the cap stays queued.
The CLI checks the status on the first line of a fixture response, including
HTTP/1.0 and HTTP/1.1. A failed run is never repeated to measure fuel.
This route has no POST, stdin, argv, directory or environment
grants. A native run requires Unix and uses a private duplex channel to the
invoking CLI. The standalone `build` command supplies no transport.

## Redirect control

Status: implemented for hosted interpretation and interpreted single files.
Local evidence only.

```semaprax
https_get_redirect(url: borrow Slice<u8>, follow: usize, observe: bool, max: usize) -> own Bytes
```

`follow` is the number of redirects the caller accepts. `observe` decides what
happens to the next one: `true` returns it without contacting its destination,
`false` fails the call. So `0usize, false` refuses redirects, `0usize, true`
observes the first, and `3usize, false` follows at most three. Statuses 301,
302, 303, 307 and 308 are redirects. `https_get` and `https_post` are unchanged.

The result is the canonical response with three more reserved fields:

| Field | Value |
| --- | --- |
| `x-semaprax-redirect-count` | redirects followed, not counting an observed one |
| `x-semaprax-destination-origin` | `https://host[:port]` of the observed destination, or of the server that answered |
| `x-semaprax-destination-authorized` | whether the host's grants include that origin |

Rust hosts get the same facts as a typed `RedirectResponse` from
`TcpNetworkProvider::https_get_with_redirect_policy`.

An observed redirect has no peer headers and no body, because both commonly
repeat the full URL. Other responses lose `location`, `content-location`,
`refresh` and any peer field starting with `x-semaprax-`. The origin omits
userinfo, path, query and fragment. It does name the host, so a secret placed in
a host name is still visible to the program.

The host grants at most eight exact origins and a ceiling of at most ten
redirects through `set_https_redirect_authority`. Without that grant the call
is denied, also for a fixture. The single-file CLI uses its `--allow-https`
hosts and a ceiling of ten. Every destination is authorized before it is
contacted. Each hop is a new GET without cookies, credentials or `Referer`.
One deadline covers the whole chain.

URLs are visible ASCII without a backslash or userinfo. The initial URL has no
fragment; a fragment in `Location` is dropped. Failures use the codes below:

| Code | Redirect cause |
| ---: | --- |
| 1 | missing, repeated or malformed `Location`, or one with userinfo |
| 2 | destination is not HTTPS |
| 3 | transport failure or the deadline passed |
| 4 | `follow` above the host ceiling, or the response above `max` |
| 6 | redirect refused or over the limit, a loop, or an origin without a grant |

These codes can follow a completed request, so they do not prove that no
request was sent. Redirect hops do not count against the response byte budget.
A fixture needs one `https` entry per hop, with the normalized URL.

Core Wasm, npm/Web and both native routes refuse the operation with `SPX-B103`
before emission. `network-run --fixture` has no redirect grant option, so there
the call fails with code 6. There is no source-level response record, and POST
has no redirect control.

```sh
cargo test --locked --lib network_provider::redirect::tests
cargo test --locked --test useful_data network_io_interpreter::https_get_redirect
```

## Public destinations

An application can require a public destination at an individual call site.

```semaprax
https_get_public(url: borrow Slice<u8>, follow: usize, observe: bool, max: usize) -> own Bytes
```

This operation retains the `network.http` effect and appears in the semantic
graph as `core.host.https-get-public`. The interpreter uses a separate provider
method. The default method refuses. A host must still grant each exact origin
and the redirect ceiling. The [redirect rules](#redirect-control), response
bounds and redacted metadata apply. An observed destination's
`x-semaprax-destination-authorized` reports the host's origin grant only.
Observation makes no DNS request or connection to that destination. A
subsequent public GET checks its address independently.

At each requested hop the live provider uses the following rules.

1. Authorize the origin, then resolve the hostname under the remaining
   deadline. IP literals go directly to the same address check.
2. Reject a mixed answer, more than 64 addresses, a port substitution,
   IPv6 scope or flow metadata, or any special address. An empty answer or
   elapsed deadline fails as transport. No alternate answer is retried.
3. Dial the first approved address in a new single-use client. Keep the
   original hostname for TLS and HTTP. Use the embedded Mozilla roots.
   Disable proxies, fallback DNS, automatic redirects, retries and reuse.
   A same-origin redirect repeats the full check.

The [address table](../src/network_provider/public/address.rs) follows the
[IANA IPv4](https://www.iana.org/assignments/iana-ipv4-special-registry/iana-ipv4-special-registry.xhtml)
and [IPv6](https://www.iana.org/assignments/iana-ipv6-special-registry/iana-ipv6-special-registry.xhtml)
special-purpose registries reviewed on 1 January 2027. IPv4 denies every
listed special block, including otherwise reachable exceptions, multicast
and reserved space. IPv6 admits only 2000::/3 outside the special blocks.
IPv4-mapped IPv6 always fails. Address classification cannot establish the
physical route, guarantee that a public server is trustworthy, or constrain
what a remote server does. The platform resolver may outlive a deadline.
A late answer cannot trigger a request. Registry changes require review.

Policy denial uses `semaprax.http.v1` code 6, distinct from transport code 3.
A denial on a later hop does not undo earlier requests. When an HTTP operation
itself fails, the interpreter's fault location names the operation and omits
its arguments, including inline URLs. Source, graphs and ordinary application
output can still contain secrets. Keep credentials out of source.

The [offline example](../examples/https-redirect/public.spx) uses a fixture
with a public literal. Keep the fixture argument to avoid live network access.
Fixtures refuse names because they have no resolver.

```sh
semaprax run examples/https-redirect/public.spx --allow-https 8.8.8.8 \
  --https-fixture examples/https-redirect/public.json
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch python3 -IB scripts/test-https-public.py
```

Only the interpreted routes admit this operation. Native and Core Wasm
adapters refuse before emission with `SPX-B103`. The [instrumented
tests](../tests/useful_data/network_io_interpreter/public.rs) check changed
answers, denied and mixed destinations, expired deadlines and the pinned
address passed to each simulated dial. No live DNS or TLS was exercised.

## Project fixtures

`semaprax.network-fixture.v3` is the deterministic carrier. It preserves v1
TCP and v2 TLS/listener fields and adds an ordered `https` array whose entries
carry exactly `url` and canonical string `response`. At most eight entries are
accepted; URLs are exact-match HTTPS values and responses obey the 65,536-byte
source result bound. A mismatched URL or undersized invocation bound fails
without consuming the queued entry.

Project Manifest v13 exposes this boundary as
`profile = "https-command-io.v1"` with an exact `network.http` capability.
The `network-run --fixture` CLI authenticates the selected project command and
replays fixture v3 without opening a socket.

The Project-v13 native target emits a real C11 HTTPS client and links it with
libcurl 7.85 or newer. Each command invocation owns one reusable easy handle,
disables proxy discovery, accepts only HTTPS through redirects, bounds the URL,
headers, body, redirects, connection cache and timeouts, and settles before
publishing output. It requires certificate and hostname verification, permits
only TLS 1.2 or TLS 1.3, requests HTTP/2 with HTTP/1.1 fallback, and embeds the
compiler-owned 146-certificate Mozilla root projection documented in
[`src/codegen/MOZILLA-ROOTS.md`](https://github.com/wavect/semaprax/blob/main/src/codegen/MOZILLA-ROOTS.md). It does not
read a host trust-store path. The deterministic gate performs an actual
encrypted localhost handshake using an explicit fixture CA; a separate ignored
public-endpoint smoke proves the production embedded-root path when public DNS
and network authority are deliberately granted.

Project v13 Core-Wasm appends one synchronous `spx_https_get_v1` import and an
independent `__spx_http_status_v1` marker. The generated npm package supplies
that import from a branded, one-invocation fixture-v3 provider, authenticates
the Wasm before instantiation, validates the returned owned-byte carrier, and
publishes output only after cleanup succeeds. It imports neither browser
`fetch`, Node sockets, nor WASI sockets. The provisioned HTTPS Browser v1 gate
executes the real generated package under Chromium, checks exact output,
one-shot invocation and tampered-Wasm rejection, and observes that every
browser request remains on the loopback fixture origin. Node executes the same
generated carrier in the Project-v13 integration suite. This is not
multi-engine or live-browser-TLS evidence.

The bounded Rust structured-task runtime exposes
`TaskScope::spawn_https_get`. It moves an explicit provider into the lexical
task, settles it exactly once on every exit path, and publishes the typed HTTP
result only after settlement. Cancellation before transport prevents the
request; started blocking I/O drains, with responses completing after the
bounded deadline discarded. This is scoped host execution, not an async
executor or SEMAPRAX native/Wasm task lowering.

Failures use the closed `semaprax.http.v1` status domain:

| Code | Meaning |
| ---: | --- |
| 1 | invalid URL |
| 2 | insecure scheme |
| 3 | transport or TLS failure |
| 4 | response or configured bound exceeded |
| 5 | unsupported negotiated HTTP version |
| 6 | authority denied |

These codes do not alter `semaprax.network.v1` or
`semaprax.network-service.v1`. The operation is appended as HIR cache tag 17;
all earlier tags retain their bytes.

## Deadlines

`https_get` reuses the reusable client's own configured request timeout. That
timeout is *not* the raw TCP provider's aggregate operation deadline, and the
two must not be described as one bound. [Bounded Language Network I/O
v1](BOUNDED-LANGUAGE-NETWORK-IO-V1.md#three-different-bounds) owns the
distinction between a per-syscall timeout, an operation deadline, and the
evaluator's invocation budget; `net_connect` and its family answer to the
provider's aggregate deadline, while `https_get` answers to the client
configuration the host installed. A host that wants one number for both sets
both.

## Redaction

A URL is program input and may carry userinfo, a token in a query string, or a
private hostname. The operation's failure surface is therefore code-only:

- `semaprax.http.v1` failures carry a domain identifier and one of six closed
  codes, and never a message, URL, host, header, or transport error text;
- `HttpsError` is a fieldless enum, so no transport detail crosses the
  provider boundary into a diagnostic;
- the canonical response projection omits the final URL, and a failed
  invocation discards both the stdout and stderr transcripts;
- the interpreter seam captures no trace events for this operation.

The URL is still a source literal: it appears verbatim in `.spx` text, in
graph JSON, and in documentation projections, exactly like any other literal.
Nothing here redacts source. What is guaranteed is that performing the request
adds no new place for those bytes to surface.
`a_credential_bearing_url_never_reaches_a_status_or_transcript` is the
sentinel regression.

## Target admission

Each target states its own behaviour; none inherits another's.

| Target | Behaviour |
| --- | --- |
| Reference interpreter without a host provider | refuses with `SPX-B103` |
| Single-file CLI with an explicit grant | GET via the CLI provider, also available to Unix `--native` through a private channel |
| Hosted interpreter seam | executes, with the host's injected provider |
| Core Wasm | executes, through one synchronous `spx_https_get_v1` `env` import |
| Project v13 npm/Web | executes, from a branded one-invocation fixture-v3 provider |
| Raw native C11 network emitter without the HTTPS adapter | rejects `network.http` with `SPX-B103` before emission |
| Project v13 native command | uses the dedicated libcurl adapter described above |
| Browser Fetch adapter | not implemented; the npm/Web lane imports no `fetch` |

The refusal test exercises `codegen::emit_hir_c_with_network_io`. That
entry produces no translation unit for the HTTPS request. The single-file
CLI regression passed with a fixture on `057a62a95`. It made no live request.

Focused evidence:

```sh
cargo test --locked --lib https_client::tests
cargo test --locked --lib network_provider::tcp::tests::tls_client_authenticates_name_and_transfers_over_loopback
cargo test --locked --lib network_provider::fixture::tests
cargo test --locked --lib wasm::http_io::tests
cargo test --locked --lib codegen::native_emit::http_io::tests
cargo test --locked --test language command_exit_status_v1::single_file_https_get_requires_a_host_and_replays_without_network
cargo test --locked --test useful_data hosted_http_profile_executes_a_turnkey_https_get
cargo test --locked --test useful_data network_io_interpreter::
cargo test --locked --test useful_data network_io_native::native_lane_rejects_https_get_precisely_and_emits_no_https_text
cargo test --locked --lib network_provider::tcp::tls_rejection_tests::
cargo test --locked --test project manifest_v13::
SEMAPRAX_HTTPS_PACKAGE_ROOT=/absolute/generated npm --prefix platform-tests/https-browser-v1 test
```

`examples/https-project` is the committed multi-module example: `src/app.spx`
performs the scripted HTTPS GET and imports `src/response.spx`, which reads a
typed status code and body length out of a borrowed view of the canonical
response. The parsers mirror `std.http`; they are written as nested `if`
expressions rather than literal `match` arms because the npm/Web semantic
recipe admits only the `Option` and `Result` variant patterns. A
`[dependencies]` import of the `std.http` package itself awaits the Package
Manifest v1 table layout, which the frozen Project v13 key-value manifest does
not carry.

The interpreter regressions cover no-provider, insecure scheme, malformed and
oversized URLs, declared and streamed response-bound overflow, an unavailable
target, and the credential sentinel. The loopback TLS rejections cover an
untrusted root and a certificate that does not name the requested host; both
are provider-level Rust evidence and neither has been driven from `.spx`
source through `net_tls_connect` against a real socket.

The live browser-fetch adapter, multi-engine browser gate,
HTTP/3, structured asynchronous execution, and language/backend task lowering
remain open. So do a typed owned `Response` record, a redirect-limit
regression, and a request-timeout regression for the reusable client.

Live browser-fetch authority, multi-engine browser evidence, HTTP/3,
structured asynchronous execution, cross-platform libcurl provisioning, and
language/backend task lowering remain open.

[HTTPS Client I/O v2](HTTPS-CLIENT-IO-V2.md) adds bounded POST with explicit
destination authorization and fixture v4; it does not change the GET contract
or promote its local evidence to hosted support.

The standalone source example `examples/https-redirect/metadata.spx` consumes
this projection into an owned `Response` with `valid`, status, redirect count,
authorization and origin fields. It accepts a deliberately narrower ASCII
header profile, validates the bounded reserved fields and header terminator,
and never exposes response body or peer headers to its caller. The origin is
validated and copied as a string only after the metadata passes. Its opt-in
fixture regression is `scripts/test-https-redirect-metadata.py --compiler
ABSOLUTE_COMPILER --scratch ABSOLUTE_EXISTING_DIRECTORY`.

This consumer does not make arbitrary HTTP payloads secret-free. For a final
non-redirect response, a peer can echo a query or other secret in its body or
in a non-reserved header. A caller that publishes the raw response bytes must
apply its own policy; the origin-only guarantee does not redact those bytes.

## Host-only session core

`network_provider::session::Session` is an opt-in host-side primitive. A
trusted host explicitly creates one for a canonical HTTPS origin and a nonzero
lifetime of at most 24 hours, passes a single-hop sender, and can call `logout`.
Sessions retain at most 16 cookies and 4096 cookie-header bytes in memory.
Only `Secure; HttpOnly; Path=/` host-only cookies are admitted; unsupported or
duplicate scope attributes are refused. Requests and redirects stay on the
same origin. Failed chains do not publish their candidate cookie changes.
The sender is trusted with credentials and must not log or persist them. The
session's result contains status and redirect count only, not response headers,
body, URL, or credentials. Existing HTTP routes remain stateless.

This core is not connected to the SEMAPRAX language or the built-in live or
fixture transports. It provides no source-level session handle or working
language session example, and does not by itself grant network authority. Its
expiry is checked at operations; it cannot erase memory at the instant a session
expires while idle. The focused host tests are `cargo test --locked --lib
network_provider::session::tests`.

A checked-source integration is available through the synchronous resumable
source driver. `examples/https-redirect/session.spx` yields scalar route indices
and receives `status * 100 + redirect_count`; `-1` explicitly logs out and
returns zero. The host creates the principal and at most eight same-origin
`SessionRoute`s, injects a trusted single-hop sender into `SessionHandler`, and
passes that handler and an explicit `CapabilityPolicy` to
`run_source_resumable`. Unknown indices, wrong request types, expiry and a
closed session refuse without exposing host error details. Cancellation and
denied capabilities stop before dispatch. The source and driver records hold
only route indices and status/count values, not URLs or cookies.

This is an opt-in Rust-hosted bridge, not an ordinary `run` CLI route, a native
or Wasm session ABI, or an ambient credential store. The host's injected sender
is trusted with cookies and must not log or persist them. The integration test
uses an in-memory deterministic response sender; run its focused harness with
`cargo test --locked --test useful_data https_session_source`.
