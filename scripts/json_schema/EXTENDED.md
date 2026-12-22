# Compile a fixed response schema with patterns and alternatives

Choose `--extended` for every [generation command](README.md#generate-and-integrate)
that uses this profile, including `--explain`. The default remains v1.
For exact decimal bounds and compound values, see the separate
[structural profile](STRUCTURAL.md).
The generator runs the compiler on a private project before returning any
source or report. The generated validator takes the same borrowed document
and returns the first error code. It reads no files and performs no network
lookups. Only the generation step needs Python.

For example, the following schema accepts `{"id":null,"x-a":1}` and
rejects `{"id":null,"x-a":0.5}` at `/patternProperties/^x-/minimum`.
An additional member called `owner` fails at `/additionalProperties`.

```sh
D=scripts/json_schema
python3 -B -I "$D/generate.py" --extended --compiler "$SPX" --scratch "$TMPDIR" <<'JSON'
{
  "type": "object",
  "properties": {"id": {"type": ["string","null"]}},
  "required": ["id"],
  "patternProperties": {"^x-": {"type": "number", "minimum": 1}},
  "additionalProperties": false
}
JSON
```

For patterns, also declare `std.data.json.utf8 = "^0.1.0"` in the
project dependencies. Keep the matching [integer reader](../../examples/json-integer/src/exact.spx).
The new report protocol is `semaprax.schema.v2` and the compact table starts
with `spx.schema.2`. The binding includes the protocol, raw schema digest,
canonical validator digest, reader digest and complete ordered error map.
Save it separately. The same schema in another profile has a different
binding. For occasional requests use [sparse responses](RESPONSES.md).

## Execution order and limits

The [default profile](README.md#admitted-profile) supplies the base rules.
The following changes apply in v2.

- Supply one type or a nonempty array of distinct types. Family constraints
  apply only to an instance of the corresponding kind, even when the schema
  omits `type`. For example, `{"required":["id"]}` accepts a string.
  Require `"type":"object"` if strings should fail.
- Signed integer literals in the schema can also be expressed as mathematically
  integral decimals or exponents. [Numeric limits](THRESHOLDS.md) compare
  even fractional instances exactly against those thresholds. `integer`
  and integer constants retain the signed 64-bit range restriction.
- Nested `$defs` and local `$ref` can address any admitted schema position.
  Decode URI fragment escapes before interpreting JSON Pointer escapes.
  A reference runs before its siblings and retains the target's error
  location. Cycles, anchors, external references, `$id`, missing targets
  and pointers into data such as `enum` entries fail generation.
- `$comment`, `title` and `description` accept strings. `readOnly`,
  `writeOnly` and `deprecated` take booleans. `examples` takes an array.
  These annotations and `default` have no effect on the input. All values
  still pass the bounded schema decoder. Unknown keywords are errors.
- [Patterns](PATTERNS.md) search decoded scalars. Each object key first
  passes `propertyNames`. Its value passes the explicit property schema
  followed by **every** matching `patternProperties` schema in sorted
  pattern order. Only unclaimed keys use `additionalProperties`, which
  can itself be a schema. A required name alone does not claim a key.
- `unevaluatedProperties: false` accepts coverage from local properties,
  patterns, explicit additional properties and one level of `allOf`,
  `anyOf` or `oneOf` branches. An accepted object collects coverage from
  all successful branches. A failed branch contributes nothing. This also
  works inside `not`, whose inner annotations stay local. The generator
  refuses deeper same-instance combinations, conditionals, dependencies
  via `dependentSchemas`. A local `$ref` on the closed schema or a flat
  branch contributes properties, patterns and explicit additional-property
  coverage from each schema in its acyclic reference chain. A branch
  contributes only when it succeeds. Referenced schemas may have `$ref`
  siblings, but combinations, conditionals, dependencies and nested coverage
  at a referenced schema are refused.
- The generator permits 65,536 schema bytes, 384 schema nodes, 24 levels
  of schema depth, 1,024 expanded visits, 32 distinct patterns and 512 KiB
  of generated source. Large inputs can still hit compiler resource limits.
  The input document limit remains 4,096 bytes and 32 container levels.
  These bounds do not guarantee that an invocation fits its fuel budget.

Above 64 nodes [sharing](sharing.py) reuses identical schema bodies. A
prepass assigns contiguous error intervals in schema traversal order.
Calls translate errors inside the shared interval to the caller's location.
Referenced nodes and their ancestors never move. Returning a failure from
a shared definition leaves the definition's code intact. The generator
checks the entire final diagnostic layout against the prepass.

## Reproduce the measurements

Follow the [setup](README.md) for a private compiler, matching library,
offline token vocabularies and scratch directory. Run separately.

```sh
D=scripts/json_schema
"$PYTHON" -B -I -m unittest discover -s "$D" -p 'test_*.py' -v
"$PYTHON" -B -I "$D/verify_extended.py" --verify "$D/local-extended.json"
```

Use `--group scale`, `members`, `coverage`, `coverage-reference`, `coverage-chain`, `regex` or `letters` for
a smaller replay. The [driver](verify_extended.py) uses the
[authored inputs and expected paths](extended_cases.py), canonical
format checks, project queries, a metered interpreter, generated C11 and
a private Core Wasm fixture. It reconstructs the expanded responses from
each sparse packet with and without a complete report. The
[external suite](../../benchmarks/cross-language-v1/ailang/schema-suite/README.md)
has its own interpreter replay.
