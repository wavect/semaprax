# Validate new schemas with a prebuilt engine

Choose this experimental v6 route when schemas change between requests and
you can install a trusted native engine once. The request process needs only
Python, a matching source tree, private scratch space, the engine and its
expected SHA-256. No schema or document selects a program or a path.

## Install once

Follow [the emitter recipe](BATCH.md) with a matching CLI and library.
Use trusted absolute paths, an existing private scratch directory and a fresh
output path in an existing private directory. The host requires POSIX pipes
and hard links. The recorded run used macOS on Apple silicon.

```sh
D=scripts/json_schema
ENGINE="$TMPDIR/schema-engine"
ENGINE_PIN=$(python3 -I -B "$D/build_runtime.py" \
  --compiler "$SPX" --emitter "$EMITTER" --cc "$CLANG" \
  --scratch "$TMPDIR" --output "$ENGINE") || exit 1
printf '%s\n' "$ENGINE_PIN"
```

[The builder](build_runtime.py) checks a fixed project, invokes the
authenticated emitter, links [the driver](native_driver.c), checks identity
and exercises valid and malformed input before publishing without overwrite.
Distribute the printed pin over a trusted channel independent of requests.
Keep it with this build. A digest calculated from an untrusted executable at
request time would merely identify that executable.

## Validate

```sh
printf '%s\n' '{"schemas":["e30="],"documents":[{"schema":0,"document":"bnVsbA=="}]}' |
  python3 -I -B scripts/json_schema/validate_batch.py \
    --engine "$ENGINE" --engine-pin "$ENGINE_PIN" --scratch "$TMPDIR"
```

The example checks `null` against `{}` and returns
`{"errors":[],"truncated":false}`. Use the same [request and session
protocol](BATCH.md#reuse-a-validator) for `--session`, `--session --prepared`
and `--packet`. A prepared handle binds a v6 report. Compiler flags and
engine flags are mutually exclusive. There is no automatic compilation on a
refusal. A failed request emits a diagnostic on stderr and exits 2. Earlier
complete frames remain published.

Each request allows 900,000 bytes, up to 32 documents of at most 4,096 bytes
and up to eight schemas of at most 65,536 bytes each. A session allows 128
requests and eight distinct schema byte strings in total. The
[transport](runtime_channel.py) reuses one child, limits each exchange to
60 seconds and allows 1,032 exchanges including admission controls. A new
schema must pass the empty-document control before use. Each diagnostic
call receives fresh execution state. Results retain the first 64 failures
and use the 65th to decide truncation. See [ordering and
locations](DIAGNOSTICS.md#which-failures-appear).

## Choose a profile

| Input | v6 runtime | v5 specialization |
| --- | --- | --- |
| Boolean schemas, type unions, local acyclic references, definitions and siblings | Yes | Yes |
| Unicode length, enum, const, exact decimal bounds and bounded multiples | Yes | Yes |
| Required, named and additional properties, names, dependencies, property counts | Yes | Yes |
| Tuple prefixes, residual items, match counts, size and uniqueness | Yes | Yes |
| All, any, exactly one, negation and conditional branches | Yes | Yes |
| Pattern and pattern properties | Refused | [Bounded patterns](EXTENDED.md) |
| Evaluated properties and items, bundled resources and supported recursive descent | Refused | [Annotation profile](ANNOTATIONS.md) |
| Arbitrary external reference fetching | Refused | Refused |

Both apply [admission](admission.py) and the [numeric and equality
limits](STRUCTURAL.md). v6 also checks unused definitions. It rejects a
recognized but excluded keyword with `runtime-keyword`, a recursive site
with `runtime-cycle`, excessive expansion with `plan-expansion` and an
oversized encoding with `plan-size`. Ordinary admission errors take
precedence. Use [the compiler route](BATCH.md) explicitly for broader
coverage.

## Representation and trust

[The host](runtime_plan.py) resolves references and lowers accepted schemas
to data with at most 1,024 visits and depth 32, subject to tighter admission
bounds. A two-byte big-endian offset locates the literal pool. Each preceding
instruction holds four big-endian unsigned 16-bit fields giving the operation,
absolute next sibling offset, diagnostic code and argument. Arguments can
point into a deduplicated pool of space-terminated JSON values. The entire
plan fits in 65,535 bytes. Only the host constructs plans. Never accept a raw
plan from a client or expose the private native protocol as a service.

[The pure SEMAPRAX function](runtime.spx) traverses the plan and borrowed
document. Predicates have independent failure ordinals. Only selected branches
emit diagnostics. The driver receives a two-byte plan length, plan and
[document batch](native_wire.py) inside a four-byte length frame. Replies
also have a four-byte length. These are private implementation details.

The [session](runtime_session.py) checks the executable pin before launch,
its embedded source identities and file metadata, then rechecks dependencies
and the plan binding on use. A trusted host and private storage are required
throughout. These checks cannot prevent replacement during a use. A
`semaprax.schema.v6` report uses `source` for the plan digest, `schema` for
the original schema digest and `integer` for the exact integer helper. Its
support map binds the engine, runtime source, driver, decimal and equality
helpers. [The compact table](table.py) uses `spx.schema.6`. A receiver
can regenerate it with `runtime_plan.lower`, `runtime_plan.bind` and
`build_runtime.identities()` using the same schema and trusted engine pin.
Replay also requires the exact documents in order. A table or packet confers
no execution authority.

See the [paired study](../../docs/AILANG-TWENTY-NINTH-REVIEW.md) for costs,
coverage and the scope of the interpreter and Wasm checks.
