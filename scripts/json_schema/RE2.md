# Go regular expressions in the schema engine

Use this opt-in profile when a schema producer uses Go's
[regexp syntax](https://pkg.go.dev/regexp/syntax). The host compiles
each distinct expression to data. [Pure SEMAPRAX](runtime.spx) matches
that data against decoded JSON strings and member names. The pattern tool
gets a single expression on stdin. It receives no documents.

Keep the [default dialect](PATTERNS.md) for existing requests, especially
ones that use ECMAScript-style dot or hex escapes. Selection is explicit for
the entire invocation, including schemas without any patterns. Neither
profile retries a failed expression in another dialect.

## Install

[Build a fresh validation engine](RUNTIME.md#install-once) for this revision.
The same engine supports both profiles. Build the [pattern tool](re2/compile.go)
once using a trusted local Go installation. The measurements used Go 1.26.12.
The command below uses only the standard library and local toolchain. Choose
a fresh private directory on the SSD and keep the resulting pin separately
from client inputs.

```sh
WORK=$(mktemp -d "$TMPDIR/re2.XXXXXX")
export GOCACHE="$WORK/cache" GOPATH="$WORK/gopath" GOTOOLCHAIN=local
export GOENV=off GOWORK=off GOPROXY=off GOSUMDB=off CGO_ENABLED=0
export GOMAXPROCS=2 GO111MODULE=off
D=scripts/json_schema
RE2_COMPILER="$WORK/compile"
go build -p=1 -trimpath -buildvcs=false -o "$RE2_COMPILER" "$D/re2/compile.go"
RE2_PIN="sha256:$(shasum -a 256 "$RE2_COMPILER" | cut -d ' ' -f1)"
printf '%s\n' "$RE2_PIN"
```

Only install an executable built from reviewed sources. A hash identifies
those bytes. It cannot certify what a program does.

## Validate and replay

This example accepts `JOB-123` and reports a pattern failure for `job-x`.

```sh
REQUEST="$WORK/request.json"
python3 -I -B - > "$REQUEST" <<'PY'
import base64, json
def b64(value):
    return base64.b64encode(json.dumps(value).encode()).decode()
schema = {"pattern": "(?i)^job-[[:digit:]]{3,5}$"}
print(json.dumps({"schemas": [b64(schema)], "documents": [
    {"schema": 0, "document": b64(x)} for x in ["JOB-123", "job-x"]]}))
PY
set -- --engine-pin "$ENGINE_PIN" --re2-compiler "$RE2_COMPILER" --re2-pin "$RE2_PIN"
python3 -I -B "$D/validate_batch.py" "$@" --engine "$ENGINE" \
  --scratch "$WORK" --packet < "$REQUEST" > "$WORK/packet"
python3 -I -B "$D/replay_packet.py" "$@" --request "$REQUEST" < "$WORK/packet"
```

Omit `--packet` for direct expanded NDJSON. The [interactive and prepared
protocols](BATCH.md#reuse-a-validator) also work with the same two extra
flags. Replay requires the original pattern executable and pin to reconstruct
the plan. It does not launch the native validation engine. The client must
retain the ordered input pairs and matching source helpers.

## What changes

| Decoded pattern | Default v6 | Go profile v7 |
| --- | --- | --- |
| `^.$` | Excludes LF, CR, U+2028 and U+2029 | Excludes LF. The `s` flag includes LF |
| `(?i)^k$` | Refused | Simple case folding, including the Kelvin sign |
| `\bcat\b` | Refused | ASCII word boundaries |
| `\p{Greek}`, `\P{L}`, `[[:digit:]]` | Refused | Unicode tables and POSIX classes from the Go toolchain |
| `^a{1000}$` | Repeat bound exceeded | Supported within the table and work limits |
| `\u0041` after JSON decoding | Matches A | Refused. Use a literal A or `\x{41}` |
| Lookaround and backreferences | Refused | Refused |

JSON unescaping happens first. Both routes search for a match and report
the location of the failing JSON token. Captures, greediness and alternation
priority do not produce submatch data. The profile only answers the boolean
schema question. This is a bounded Go dialect, with no claim of general
ECMAScript compatibility.

## Bounds and binding

- Each pattern is at most 256 UTF-8 bytes. The [compiler](re2/compile.go)
  bounds estimated expansion and program instructions at 10,000 each. It
  limits closure visits and consuming probes to a shared counter of
  20 million. It allows up to 4,096 states and 8,192 scalar intervals per
  row within the 65,535-byte plan. Some valid Go expressions exceed these
  bounds. Look for `re2-limit` or `plan-size`.
- The [host](re2_compiler.py) checks an absolute executable and its SHA-256
  before first use and monitors file identity on reuse. It caches up to 256
  successful patterns across the invocation's eight schemas. Each tool
  launch has a ten-second deadline and a 65,535-byte response cap. The Go
  runtime receives a 64 MiB soft memory goal. The trusted tool and storage
  must remain under the operator's control.
- The host and the SEMAPRAX validator independently check the table. The
  big-endian header contains a 16-bit byte size, marker bytes 0 and 2, and
  a 16-bit state count. A 16-bit offset per state locates its row relative
  to the header. Each contiguous row has a 16-bit interval count, a byte
  acceptance flag and pairs of inclusive 24-bit upper bounds and 16-bit
  destinations. State zero starts the search. Strictly increasing intervals
  must end at U+10FFFF. The runtime binary-searches the row for each scalar.
- `semaprax.schema.v7` uses the `spx.schema.7` table. Its support map adds
  `re2-compiler` to the [v6 identities](RUNTIME.md#representation-and-trust).
  The plan digest includes the exact compiler output. Pins and packets are
  profile-specific. A stale tool or packet fails before publication.
  Syntax errors return `re2-syntax` with the schema pointer. Invalid tables
  return `re2-table`.

See the [local comparison](../../docs/AILANG-THIRTY-FIRST-REVIEW.md) for
transfer costs, timing and the limits of the test evidence.
