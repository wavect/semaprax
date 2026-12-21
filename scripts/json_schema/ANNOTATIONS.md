# Track evaluated JSON properties and array items

Use `--annotations` when a schema closes an object or array after combining
several rules. This experimental v4 profile builds on the
[structural profile](STRUCTURAL.md). It generates ordinary pure SEMAPRAX
for one fixed schema. The caller supplies only the document at runtime.

For example, the following schema accepts `[5,"ready",null]`. The prefix
accounts for the first number and `contains` accounts for every matching
string. The remaining items must be null. In `[5,"ready",7]` the third
element fails at `/unevaluatedItems/type`.

```sh
D=scripts/json_schema
work=$(mktemp -d "$TMPDIR/annotations.XXXXXX")
printf '%s' '{"type":"array","allOf":[{"prefixItems":[{"type":"integer"}]},{"contains":{"type":"string"}}],"unevaluatedItems":{"type":"null"}}' > "$work/schema.json"
set -- -I -B "$D/generate.py" --compiler "$SPX" --scratch "$work" --annotations
python3 "$@" < "$work/schema.json" > "$work/report.json"
python3 "$@" --table < "$work/schema.json" > "$work/table.json"
python3 "$@" --source < "$work/schema.json" > "$work/validator.spx"
```

Use the [v3 project layout](STRUCTURAL.md) with the generated validator.
Keep the binding from the trusted generation separate. Both the
`semaprax.schema.v4` report and the `spx.schema.4` compact table bind
the schema, source, helper hashes and ordered errors. [Sparse responses](RESPONSES.md)
can transmit just the observed rows. Codes 0, 1 and 2 retain the meanings
success, document failure and input limit. Later codes identify the first
failing schema rule. A false fallback reports `false` at the fallback's
pointer. A nested type failure identifies its own `type` pointer. These
are schema locations. The [v5 profile](DIAGNOSTICS.md) adds instance
paths and indexed failures in a separate protocol.

## Coverage rules

[Draft 2020-12 section 11](https://json-schema.org/draft/2020-12/json-schema-core#section-11)
uses successful evaluations at the current instance location.

- A reference contributes its target alongside its siblings. Every
  successful `anyOf` branch contributes, even after the first success.
  An unsuccessful ancestor discards all annotations below it. A negated
  assertion contributes nothing. A cousin cannot see another branch's work.
- A successful `if` contributes alongside the selected `then`. On failure
  only the selected `else` can contribute. A standalone `if` is allowed.
  A dependency contributes only when the decoded trigger name is present.
- Object coverage uses `properties`, `patternProperties` and explicit
  `additionalProperties`. Merely requiring a key does not evaluate its value.
  Array coverage uses `prefixItems`, explicit `items` and individual
  `contains` matches, even with `minContains` set to zero.
- Boolean and schema fallbacks apply to uncovered values of the matching
  container kind. A successful inner fallback covers that entire container.
  Evaluating a member's value cannot mark its siblings as covered.

The [planner](annotations_v4.py) reuses direct results and gates nested
replays by parent success. It stops at 64 same-instance schema objects
per fallback (including repeated paths). Replayed calls and dependency
scans count against the 1,024 expanded-work limit. These counts describe
the schema expansion. Actual execution also depends on the input. The
v3 document, depth, numeric, pattern, generated source and fuel limits
still apply. A compiler or execution failure supplies no verdict.

## References and authority

The default is an acyclic graph of local JSON Pointers. There are two
additional bounded forms.

1. [Bundled resources](resources_v4.py) may name an HTTPS root using a
   lowercase ASCII host and a simple absolute path. Direct root `$defs`
   children may declare unique `./name` identifiers. A reference can
   select an embedded resource by identifier or a pointer within the
   current resource. A `$dynamicRef` of the form `#name` requires a
   matching `$dynamicAnchor` in its own resource. An outer root anchor
   of that name takes precedence. Ambiguous transitions, missing targets,
   duplicate anchors, nested resources and simultaneous static and
   dynamic references fail admission. Identifiers are compared locally.
   No URI is fetched.
2. In an unbundled schema the sole reference may be exactly `{"$ref":"#"}`
   as a direct root property schema or the root's `items` schema. The
   scanner bounds the descent to 32 containers. The generator specializes
   the root for each depth plus the terminal value and charges 33 times
   its expansion cost. This keeps generated call graphs acyclic. General
   cycles and same-instance recursion remain errors.

## Replay

Use the [extended replay environment](EXTENDED.md#reproduce-the-measurements)
with absolute paths to a matching CLI and library. Run each command separately.

```sh
D=scripts/json_schema
"$PYTHON" -I -B -m unittest discover -s "$D" -p 'test_annotation*.py'
"$PYTHON" -I -B -m unittest discover -s "$D" -p test_resources_v4.py
"$PYTHON" -I -B "$D/verify_annotations.py" --scratch "$TMPDIR" --verify "$D/local-annotations.json"
```

Use `--group decisions` without `--verify` to replay just the conditional
and dependency cases. The [independent corpus](../../benchmarks/cross-language-v1/ailang/schema-suite/ANNOTATIONS.md)
checks two complete upstream keyword files in the interpreter.
