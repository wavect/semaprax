# Generate a checked JSON validator

For changing schemas, [install the runtime engine](RUNTIME.md) once and
pass schema bytes alongside the documents in each batch.

Use [generate.py](generate.py) to turn a fixed response schema into ordinary
SEMAPRAX source. The generated function borrows the original UTF-8 bytes.
It returns zero for an accepted document or an integer identifying the
first failed rule. It has no network, filesystem or process capabilities.

To check a document directly or retrieve several failures with byte offsets
and instance pointers, use the [v5 diagnostic command](DIAGNOSTICS.md).
For repeated validation, [prepare one or more schemas](BATCH.md) and pass
documents directly to the resulting native validators.

This experimental tool implements a bounded subset of
[JSON Schema Draft 2020-12](https://json-schema.org/draft/2020-12).
[The sample](envelope.json) checks an object with an array of exact IDs,
dependent fields, alternatives and a tuple. For example, `{"ids":[0]}`
passes. `{"ids":[4]}` fails the `multipleOf` rule in a shared definition.

Use the [extended profile](EXTENDED.md) for type unions, local reference
siblings, Unicode patterns, schema-valued fallbacks, larger schemas and
[sparse responses](RESPONSES.md). The instructions below describe the
default v1 profile.

The [structural profile](STRUCTURAL.md) adds decimal constraints and
structured equality. Use [annotations](ANNOTATIONS.md) to close objects
and arrays across nested branches, dependencies and bundled references.

Choose the [structural profile](STRUCTURAL.md) for precise decimal
thresholds and multiples, compound constants, mathematical integers and
array uniqueness. [Grouped responses](GROUPED.md) can transfer several
result batches under one binding.

## Generate and integrate

From the repository root set `SPX` to an absolute path to the matching
SEMAPRAX executable and `TMPDIR` to a private absolute scratch directory.
Use Python 3.11 or later. These commands create two outputs in a fresh
directory. The tool reads the schema only from stdin.

```sh
D=scripts/json_schema
work=$(mktemp -d "$TMPDIR/schema.XXXXXX")
set -- -I -B "$D/generate.py" --compiler "$SPX" --scratch "$work"
python3 "$@" < "$D/envelope.json" > "$work/report.json"
python3 "$@" --source < "$D/envelope.json" > "$work/validator.spx"
```

Check both exit statuses and the source digest before integrating. The
generator formats, checks canonical formatting and checks an isolated
Project with the selected compiler. Failure returns exit 1 and a JSON
diagnostic on stderr, with no candidate on stdout. Shell redirection can
still create or truncate a destination. Always stage privately.

Include `validator.spx` and the matching [exact reader](../../examples/json-integer/src/exact.spx)
in an `owned-data-api.v1` project with `std.data.json.query` and
`std.data.json.scan` at 0.1.0. Follow the [manifest and caller](generate.py).
Import `schema.generated.validate` from `schema.generated` and call
`validate(input)` with a borrowed `Slice<u8>`. Use one generated module
per project. Helper functions assume validated positions and are internal
to the generated algorithm. Check the integrated caller again. An error
table carries no permission to accept input or to publish code.

## Decode a result

The default report binds the original schema bytes, canonical validator,
exact integer helper and ordered error rows. The index is meaningful only
with its matching table. Codes 0, 1 and 2 mean success, invalid document
and input over 4,096 bytes. A malformed document includes invalid Unicode,
decoded duplicate keys, trailing input and depth above 32. The scanner
validates all branches before the first schema rule. A compiler failure
or exhausted execution budget is a separate failure, never a success code.

To inspect a code, supply the saved binding and the original schema.

```sh
binding=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["binding"])' "$work/report.json")
python3 "$@" --explain "$binding" 3 < "$D/envelope.json"
```

The path points to a **schema keyword**, not the byte offset or a unique
instance element. A failing item in a shared definition reports that
definition. Object and array traversal follow input order. Member checks
precede missing keys, counts and dependencies. Required lists keep source
order. Dependency triggers use sorted decoded names. Conditions evaluate
only the selected arm. Failed predicates in `contains`, `not`, `oneOf` and
`anyOf` contribute to the enclosing result.

Use `--table` to send a smaller [lossless table](table.py) once. Pass the
exact returned bytes and a separately retained binding to `unpack`.
When a pointer's last component equals its rule name, that pointer alone
suffices. Exceptions retain both strings. The decoder reconstructs the
standard rows, checks the digest and requires the canonical wire. The
binding detects mismatches. It does not authenticate a caller or prove
that a particular document produced the supplied code.

## Admitted profile

- Boolean schemas, `{}`, one explicit `type`, scalar `const` and `enum`,
  `allOf`, `anyOf`, `oneOf`, `not` and `if` with at least one branch.
  Groups and enums take 1–8 entries. Constants accept null, booleans,
  UTF-8 strings up to 64 bytes and signed 64-bit integers. Boolean and
  integer equality are distinct. Enum entries must be unique.
- Root `$schema` may identify the 2020-12 dialect. Root `$defs` supports
  acyclic `#/$defs/name` references, with ASCII letters, digits, dot,
  hyphen, underscore and `~0` or `~1` escapes. A reference has no assertion
  siblings. Missing targets, unused invalid definitions, cycles, remote
  references and percent-encoded fragments fail generation.
- Family-specific keywords require their explicit type. Objects admit
  `properties`, `required`, Boolean `additionalProperties`, `minProperties`,
  `maxProperties`, `dependentRequired` and `dependentSchemas`. Each list or
  mapping admits up to 16 entries, with up to 32 distinct tracked names
  per object and 64 UTF-8 bytes per name. Keys use decoded byte equality.
- Arrays admit `prefixItems` (1–8 entries), `items`, `minItems`, `maxItems`,
  `contains`, `minContains` and `maxContains`. A prefix does not require
  corresponding items. The match count includes the prefix. Without an
  explicit lower bound, `contains` needs at least one match.
- Strings admit `minLength` and `maxLength` in Unicode scalar values, with
  no normalization. Count bounds are integers from 0 to 65,535.
- `number` admits any strict JSON number. `integer` additionally requires
  exact signed 64-bit conversion and supports `minimum`, `maximum`,
  `exclusiveMinimum`, `exclusiveMaximum` and positive `multipleOf`.
  Schema numbers must use integer literals. Instance fractions and
  exponents are evaluated exactly. This range is narrower than the
  mathematical integer domain in JSON Schema.

[Admission](admission.py) rejects unsupported keywords, including pattern,
format, unevaluated properties, annotations and compound constants. It
limits the input schema to 16 KiB, JSON nesting to 64, schema nodes to 64,
schema depth to 12, static expansion to 128 node visits and generated
source to 128 KiB. Generation can also fail at the compiler's own limits.
The static bound counts schema edges. It does not bound every execution.
Large objects incur quadratic duplicate checking, and array checks repeat
per item. Keep the normal execution budget in force.

## Replay the evidence

Set `SPX_RLIB` to the matching library in the build's `deps` directory,
`PYTHON` to Python 3.13 with tiktoken 0.12.0, and `TIKTOKEN_CACHE_DIR`
to a populated cache for both encodings. Rust, C11 and Node.js are needed.

```sh
"$PYTHON" -B -I -m unittest discover -s "$D" -p 'test_*.py' -v
"$PYTHON" -B -I "$D/verify.py" --verify "$D/local.json"
```

The [verifier](verify.py) checks canonical source and a Project graph query.
It checks hand-authored results on native C, a repeated private Core Wasm
fixture and [metered interpreter groups](steps.rs). The interpreter control
removes only the decoded first-byte filter from the validator. All groups
use the compiler's ordinary step limit. The [capture](local.json) includes
the complete responses' token counts and [setup-inclusive comparisons](costs.py).
See the [study](../../docs/AILANG-EIGHTEENTH-REVIEW.md) for the actual costs.
