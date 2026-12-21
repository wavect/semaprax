# Validate new schemas with a prebuilt engine

For schemas written with Go regex syntax, see the [optional v7 profile](RE2.md).
It shares this engine and requires its own pinned pattern compiler during
admission and packet replay. Commands below use v6.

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
| Pattern and pattern properties | [Bounded DFA](runtime_pattern.py) | [Bounded patterns](EXTENDED.md) |
| Evaluated properties and items, bundled resources and supported recursive descent | Yes | [Annotation profile](ANNOTATIONS.md) |
| Arbitrary external reference fetching | Refused | Refused |

Both apply [admission](admission.py) and the [numeric and equality
limits](STRUCTURAL.md). v6 also checks unused definitions. It rejects a
recognized but excluded keyword with `runtime-keyword`, unsupported cycles
with `cycle`, excessive expansion with `plan-expansion` and an
oversized encoding with `plan-size`. Ordinary admission errors take
precedence. [Specialization](BATCH.md) has its own generated-source limits
and can be useful when the data plan is too large. A pattern with a Unicode
letter class carries pinned classification data in the plan.

## Replay a packet without the engine

Save the exact batch request locally. For a single request, use the same
source revision and trusted engine digest at both ends.

```sh
python3 -I -B scripts/json_schema/validate_batch.py --packet \
  --engine "$ENGINE" --engine-pin "$ENGINE_PIN" --scratch "$TMPDIR" \
  < "$REQUEST" > "$PACKET"
python3 -I -B scripts/json_schema/replay_packet.py --engine-pin "$ENGINE_PIN" \
  --request "$REQUEST" < "$PACKET"
```

`REQUEST` names an absolute regular file. The second command needs neither
an installed engine nor a scratch directory. It rebuilds the tables from the
decoded schema bytes and local helpers and checks the ordered schema and
document bindings before expanding the packet to NDJSON. The outer JSON
envelope can be reformatted. Any change to the decoded inputs, order of
distinct input pairs, engine pin or bound sources invalidates the binding.
This verifies correspondence and framing. It cannot authenticate the sender
or establish that the diagnostics are true. Use a trusted channel or run
validation again when the producer is untrusted.

## Representation and trust

[The host](runtime_plan.py) resolves references and lowers accepted schemas
to data with at most 1,024 visits and depth 32, subject to tighter admission
bounds. A two-byte big-endian offset locates the literal pool. Each preceding
instruction holds four big-endian unsigned 16-bit fields giving the operation,
absolute next sibling offset, diagnostic code and argument. Arguments can
point into a deduplicated pool of space-terminated JSON values and
length-prefixed pattern tables. The entire
plan fits in 65,535 bytes. Only the host constructs plans. Never accept a raw
plan from a client or expose the private native protocol as a service.

[The pure SEMAPRAX function](runtime.spx) traverses the plan and borrowed
document. Predicates have independent failure ordinals. Only selected branches
emit diagnostics. Instructions 36 and 37 replay successful annotations for
uncovered members and elements. Instruction 38 isolates reference and
`allOf` scopes. Instructions 39 and 40 consume a checked DFA for a string
or a member name. Each row partitions the alphabet by ascending inclusive
upper bounds. The table stores the destination and an acceptance flag per
state. The optional Unicode Letter boundaries select the second alphabet.
Instruction 41 can return to the root rule only through a direct property
or item that consumes a child value. The scanner bounds descent to 32 levels.
The [resource resolver](resources_v4.py) works entirely within the supplied
schema and refuses unsupported dynamic scope changes.

The driver receives a two-byte plan length, plan and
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

Rebuild after a runtime source change. An older executable with its correct
old pin still fails the embedded identity check. The expanded vocabulary
preserves the v6 table shape. Bindings and plans are specific to their build.

See the [paired study](../../docs/AILANG-THIRTIETH-REVIEW.md) for costs,
coverage and the scope of the interpreter and Wasm checks.
