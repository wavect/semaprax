# Validate structured choices, decimal bounds and array uniqueness

Use `--structural` when you need JSON value equality or exact decimal
constraints. The default [v1](README.md) and opt-in [v2](EXTENDED.md)
remain available. This v3 profile includes the v2 applicators and changes
the numeric domain and value comparisons described below.

For example, the following schema describes a list of distinct prices in
quarter units. It accepts `[0.25, 0.5]`, rejects `[0.25, 25e-2]` at
`/uniqueItems` and rejects `[0.251]` at `/items/multipleOf`.

```sh
D=scripts/json_schema
work=$(mktemp -d "$TMPDIR/structural.XXXXXX")
printf '%s' '{"type":"array","items":{"type":"number","minimum":0,"multipleOf":0.25},"uniqueItems":true}' > "$work/schema.json"
set -- -B -I "$D/generate.py" --compiler "$SPX" --scratch "$work" --structural
python3 "$@" < "$work/schema.json" > "$work/report.json"
python3 "$@" --source < "$work/schema.json" > "$work/validator.spx"
python3 "$@" --table < "$work/schema.json" > "$work/table.json"
```

Use the [generator's project layout](generate.py). Include
[exact.spx](../../examples/json-integer/src/exact.spx),
[decimal_value.spx](decimal_value.spx), [equality.spx](equality.spx)
and the generated validator. Keep manifest paths in byte order.
Declare `std.data.json.query` and `std.data.json.scan` at 0.1.0, plus
`std.data.json.utf8` for patterns. Check the integrated project before
calling `schema.generated.validate` on a borrowed byte slice. The
generated code needs no Python runtime, host parser or network access.

## What v3 accepts

- A [strict document](../../docs/STRICT-JSON-SCAN-V1.md) of up to 4,096
  bytes and 32 container levels. Decoded duplicate keys are errors.
  Every explicit numeric exponent has magnitude at most 10,000. Even
  numbers in unused members must meet this bound. Strings such as
  `"1e50000"` remain ordinary text.
- A [mathematical integer](DECIMAL-VALUE.md) can exceed signed 64-bit
  storage. For example, `1e308` passes `integer`. Validation never
  promises a later machine-integer conversion will fit. Use the exact
  reader when your application needs that additional constraint.
- `minimum`, `exclusiveMinimum`, `maximum` and `exclusiveMaximum`
  accept decimal bounds. `multipleOf` takes a positive number with at
  most 17 significant coefficient digits after removing trailing zeros
  and normalized decimal power from −10,000 through 10,000. The
  generator refuses unsupported divisors. Numeric keywords ignore
  nonnumbers unless a separate type constraint excludes them.
- `const` and up to 16 `enum` members can contain any admitted JSON
  value, each limited to 4,096 compact UTF-8 bytes and 32 levels.
  The empty enum always fails. The profile rejects duplicate options,
  including mathematically equivalent numbers and reordered objects.
  Keywords inside these literal values are data, even `$ref`.
- [Equality](EQUALITY.md) compares decoded strings without normalization,
  object members by key, arrays in order and numbers by value. Booleans
  remain distinct from numbers. `uniqueItems: true` applies this comparison
  to every array element after other array checks. It stops at the first
  duplicate. Pairwise comparison can require quadratic work. Ordinary
  compiler limits and interpreter fuel can still stop a large project
  or invocation. Such a failure supplies no validation verdict.

## Results and replay

Results retain the standard codes 0 for success, 1 for an invalid
document and 2 for an input limit. Other codes identify the first failed
schema rule. The path names the keyword, including `/uniqueItems` for
a duplicate. The code does not encode the duplicate's array index.
The `semaprax.schema.v3` report and `spx.schema.3` table include digests
of both additional helpers. Keep the report binding separately. A stale
binding or changed helper fails the table check. A binding cannot prove
who ran a validator or which input it saw.

Use [sparse output](RESPONSES.md) for a single response and
[grouped packets](GROUPED.md) to share the same error mapping across
multiple calls. The [live driver](verify_structural.py) compares raw
JSON pairs by validating their two-element array with `uniqueItems`.
It also checks nested choices, numeric outcomes and exact paths. All
groups use the same local setup as the [extended replay](EXTENDED.md#reproduce-the-measurements).

```sh
D=scripts/json_schema
"$PYTHON" -B -I -m unittest discover -s "$D" -p test_structural.py -v
"$PYTHON" -B -I "$D/verify_structural.py" --verify "$D/local-structural.json"
```

See the [independent suite](../../benchmarks/cross-language-v1/ailang/structural-suite/README.md)
and [AILANG comparison](../../docs/AILANG-TWENTIETH-REVIEW.md) for the
measured results and limits.
