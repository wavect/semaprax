# Mixed-schema native validation

For an installed engine that accepts new schemas without compiler access,
see [the v6 route](RUNTIME.md). It shares the request and framing rules below.
The compiler setup and trust description here apply to specialization.

Use [validate_batch.py](validate_batch.py) for several documents or repeated
requests with the [v5 vocabulary and diagnostics](DIAGNOSTICS.md).
The command accepts one UTF-8 JSON request of at most 900,000 bytes on stdin.
This example checks `null` against `{}`.

```json
{"schemas":["e30="],"documents":[{"schema":0,"document":"bnVsbA=="}]}
```

The `schemas` array holds one to eight standard, padded, canonical base64
encodings of raw schema bytes (at most 65536 bytes each). `documents` holds
one to 32 entries. Each entry has exactly `schema`, a zero-based integer index,
and `document`, canonical base64 for up to 4096 raw bytes. Every schema entry
must be referenced. Identical schema bytes share a private native session and
results retain document order. Duplicate JSON fields, extra fields, invalid
references and noncanonical base64 are refused.

Run with absolute paths to the SEMAPRAX compiler, the executable built from
[emit_entry.rs](../../benchmarks/cross-language-v1/ailangcore/emit_entry.rs),
Clang, and an existing private scratch directory. Build the emitter against
the same trusted compiler library as the CLI. Set `SPX_RLIB` to that exact
library in the private build's deps directory. Choose a fresh `EMITTER` path.

```sh
rustc --edition=2021 -L "dependency=$(dirname "$SPX_RLIB")" \
  --extern "semaprax=$SPX_RLIB" benchmarks/cross-language-v1/ailangcore/emit_entry.rs \
  -o "$EMITTER"
python3 -I -B scripts/json_schema/validate_batch.py \
  --compiler "$SPX" --emitter "$EMITTER" --cc "$CLANG" --scratch "$TMPDIR" < request.json
```

Successful stdout is expanded diagnostic NDJSON. Use `--packet` for the mixed
packet instead. Both routes fully expand and validate the packet and check
session dependencies before publishing any output. A refused or unavailable
request emits a JSON diagnostic on stderr and exits 2, without stdout. A
successfully produced batch exits 0 even when individual documents fail schema
validation. Temporary sessions are removed on exit.

## Reuse a validator

With `--session`, stdin consists of up to 128 complete LF-terminated request
JSON lines, each in the same format. At most eight distinct schema byte strings
may appear over the entire invocation. Private sessions are reused within the
invocation and checked for dependency drift before reuse and before each
publication. Each successful request immediately flushes one JSON array of
expanded reports on a single line. With `--packet` it flushes one mixed packet
line instead. A refusal stops the session. Prior frames remain published, the
failed request produces no frame, and subsequent requests are not processed.
Scratch sessions are removed on normal exit. There is no durable cache.

`--session --prepared` uses a handshake to avoid resending schema bytes. The
first LF-terminated line supplies one to eight distinct canonical base64
schema byte strings, for example `{"schemas":["e30="]}`. After preparing and checking all of them,
the command flushes `{"ready":["<binding>",...]}` in schema order. Each
subsequent line, up to 128, has the form
`{"bindings":["<binding>"],"documents":[{"schema":0,"document":"bnVsbA=="}]}`.
Bindings must be distinct, known from this handshake, and all referenced by a
document. Document indexes refer to the current frame's binding array. The
same limits, result framing, pin checks, refusal behavior and cleanup apply as
in ordinary session mode. `--prepared` requires `--session`.

## Send compact document groups

Add `--slots` to `--session --prepared` when you control both ends of a
single ordered stream. Send the usual setup line and read the complete
`ready` list. Check it against your expected schema bindings in order.
Send the same list once under `use`. For example, with two bindings the
confirmation and first request have this shape.

```json
{"use":["<first binding>","<second binding>"]}
{"rows":[[1,"null","{\"x\":1}"],[0,{"b64":"/w=="}],[1,""]]}
```

Confirmation has no separate response. A missing, stale or reordered
confirmation ends the session. Each group begins with a zero-based slot
from the confirmed list and contains one or more documents. Groups may
repeat and frames can use any subset of slots. Results follow the input
order across groups. The example sends four documents, including a byte
with value 255 and a zero-length input.

Write a document as a string containing its original UTF-8 text. Preserve
escapes, duplicate keys and whitespace inside that text. Use a single
`b64` field containing canonical padded base64 for arbitrary bytes. Never
decode the inner document to a JSON object and serialize it again.
Each frame carries 1–32 documents of at most 4,096 bytes each, with
the same line and 128-frame limits as prepared mode. Validation and
`--packet` output are unchanged. Keep the original setup, bindings and
document bytes for replay. A frame by itself cannot identify the session.

## What the host trusts

Only run with trusted absolute tool paths, a trusted system toolchain and
private storage. The host generates a fixed entry, authenticates the project
through the emitter, and links a [private C driver](native_driver.c) with
the emitted code. Documents travel as length-prefixed bytes on stdin.
The [wire decoder](native_wire.py) checks framing and word shapes. The
v5 renderer checks codes, document locations and bindings. Before any
handle becomes ready, a zero-byte document must produce exactly the invalid
JSON code and the end marker. Every new native invocation has a 60-second
timeout. A timeout ends the session.

The host checks content digests for source, helpers, driver, emitted C and
executable, plus file identity and metadata for caller-selected tools.
These checks detect drift between steps. They cannot protect against a
host that replaces a file during use. The internal C symbols depend on the
chosen compiler. This route provides local native execution only. The
ready binding identifies the v5 table, confers no authority and cannot
select a tool or load a binary. A receiver of compact responses needs
the same [table, ordered inputs and pinned bindings](DIAGNOSTICS.md#send-and-replay-a-compact-packet).

See [prepared slot replay](SLOT-REPLAY.md) to expand a saved packet
offline using the three handshake lines and its exact input frame.
