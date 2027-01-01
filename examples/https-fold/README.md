# Fold an HTTPS body without staging it

The [checked command](src/app.spx) counts bytes, sums their unsigned
values, counts LF delimiters and tracks the longest line across reads.
It accepts arbitrary binary input and emits four decimal numbers on one
line. A final unterminated record contributes to the longest line. The
sum is a statistic and provides no integrity guarantee.

Only the Rust host selects a URL and opens the network. The native
consumer receives stdin and writes stdout. The command profile also
declares argument and stderr access. It receives no file handle, socket,
credential or process execution capability.

## Try the consumer

Use the repository root and a private empty directory for `WORK`.

```sh
"$SPX" build --manifest-path examples/https-fold/semaprax.toml --target native --output "$WORK/fold"
printf 'abc\n1111' | "$WORK/fold"
```

Expect `8 500 1 4`. For the complete TLS and replay path see
[`checked_summary`](../../tests/useful_data/https_body.rs).

## Drive the provider

Import `HttpsBodyGrant`, `HttpsBodyLimits`, `HttpsBodyProvider` and
`HttpsBodyPull` from `semaprax::network_provider::https_body`. Inject
a TLS transport that authenticates the server and provides a total
invocation deadline. Supply a cancellation flag shared with the host.
Use `HttpsBodyGrant::get` with one exact HTTPS URL and explicit limits.
Keep the URL out of errors and telemetry. This route sends no cookies or
authentication headers and follows no redirects.

1. Construct the provider and call `open()` once. Alternatively, inject it
   as a `NetworkProvider` for one invocation using the TLS connection and
   single-byte start marker described in the [event client](../../docs/SSE-CLIENT-V1.md).
2. On each `pull()`, forward the 1–4,096 bytes of a `Chunk` to the consumer.
   Wait for it to accept the bytes before pulling again. The provider
   does not run a background reader. A host should bound its own sink
   writes and stop if a consumer fails.
3. Treat each prefix as provisional. Only `Complete` confirms all framing.
   Call `settle()` on success, error or early stop. Close stdin and collect
   the command's result. Publish only after both completion and a successful
   command exit. A shorter prefix can itself be a valid record feed.

The HTTP/1.1 response must have status 200 and either one Content-Length
or chunked framing. Compression, ambiguous lengths, close-delimited
bodies and truncation fail. Limits apply separately to declared and
received body bytes (16 MiB maximum) and request plus response wire bytes
inside TLS (32 MiB maximum). The default idle limit is ten seconds.
Transport waits count toward idle time. Time between pulls still counts
toward the total deadline. Cancellation cannot interrupt a blocking
handshake or write before the transport returns. The first stream failure
closes the connection and remains available through `failure()`.

## Local evidence

The focused macOS run used a private loopback CA and scripted reads.
A native consumer and an independent Rust reference agreed on 5,246,979
binary bytes and a 1,878,090-byte feed with 130,000 records, through
both TLS and offline replay. A truncated feed produced no accepted
summary. Scripted responses of 65,537, 1,048,576 and 8,388,608 bytes
each peaked at 4,096 buffered HTTP bytes. This counter measures undecoded
input and unfinished framing sections. It excludes returned chunks,
consumer memory, TLS and kernel buffers.

The [tests](../../tests/useful_data/https_body.rs) also exercise
early stop, cancellation, deadlines, refusal before dispatch, stalled
consumers and malformed framing. Only the Rust provider and the native
stdin consumer were exercised. Browser Fetch, HTTP/2 streaming, public
endpoints and automatic deployment are outside this example.
