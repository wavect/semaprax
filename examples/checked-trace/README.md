# Follow a browser action through a service

The [order program](src/policy.spx) runs twice, once in Chromium and once
in a Node service. The browser starts a trace when the user clicks. Its
request carries a `traceparent` header. The service continues that trace,
records work on the order and returns a response. Both sides send their
finished spans to a separate local collector.

## Run locally

Use an empty output directory, Node, Chromium and an existing Playwright
installation. Set `PLAYWRIGHT` to the absolute path of its package directory.
The browser test opens loopback listeners and starts a headless browser.

```sh
p=examples/checked-trace
h=platform-tests/checked-trace-v1
"$SPX" build --manifest-path "$p/semaprax.toml" --target npm -o "$WORK/pkg"
"$SPX" test "$p/semaprax.toml"
node --expose-gc "$h/check.mjs" "$WORK/pkg"
node "$h/browser.mjs" "$WORK/pkg" "$PLAYWRIGHT"
```

## What can leave the application

The [host](../../platform-tests/checked-trace-v1/trace.mjs) takes a grant,
a sampling decision, capacity, entropy source and clock. The checked
`order_trace` function emits a command at each milestone. Phase 1 starts
the browser action, 2 continues the request, 3 opens a work span, 4 emits
`accepted` and 5 emits `done` on success. A denied grant produces no
command. The sink also runs checked admission and publication rules.
The host owns the network destination and must grant delivery separately.

Only lowercase version 00 trace headers with two nonzero IDs and exactly
two hexadecimal flag digits can link requests. The sampled bit and both
local decisions must allow collection. Bad headers leave this example's
order untraced. They convey no identity or permission. Trace IDs allow
correlation and should be treated as sensitive. Supply fresh, independent
randomness in applications. The seeded generator is only for replay.

A tracer holds at most 4,096 span and event records together. Events have
one nonnegative, safe integer field, `count`. Use it for public counts only.
Extra properties, request bodies, credentials and cookies are excluded.
The checked start rule accepts local work children of active service spans
and rejects forged handles. A successful parent waits for its children.
Failure or cancellation closes outstanding descendants inside out. A late
callback cannot settle twice. A failed clock at close uses the last
observed time. A full buffer can drop events but never prevents closing.
Drain releases finished records. Delivery is best effort, with no retry
after collector refusal. A sink failure preserves the application outcome.

The [independent reader](../../platform-tests/checked-trace-v1/consumer.mjs)
checks the JSON tree and rejects additional fields and broken links. This
is a local application protocol. It uses no OTLP backend and requires no
changes to the [Rust reference host](../../docs/REFERENCE-SERVICE-HOST-V1.md).

## Local observations

On macOS arm64 with Node 24.15.0, 11 scripted checks and 21 Chromium
cases passed. The correlated order sent 790 JSON bytes across two posts
for three spans and three events. The seeded replay sent identical bytes.
The consumer also rejected altered batches. The WebAssembly SHA-256 was
`4a3c94764aad142237d6fc6aafe350274b78f8060d92797ec256f69658fd9148`.

The separate Node cost probe ran 500 warmups and 2,000 timed requests
per mode. Its request records three spans and **four** events. The
following medians exclude the browser, network and HTTP delivery.

| Mode | Record µs | Drain and encode µs | JSON bytes | Records | V8 heap bytes per request |
| --- | ---: | ---: | ---: | ---: | ---: |
| On | 25.96 | 2.63 | 790 | 7 | 77,681 |
| Unsampled | 4.21 | 0.08 | 0 | 0 | 18,423 |
| Denied | 2.38 | 0.08 | 0 | 0 | 11,054 |

Tracing also sends a 55-byte header value. The heap column measures
temporary and retained V8 heap growth in batches without a collection.
It excludes external buffers and Wasm memory. These local samples are
not limits or throughput guarantees.
