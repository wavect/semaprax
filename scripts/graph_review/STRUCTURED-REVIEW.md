# Review record fields, variant tags and payloads

Use v2 when a policy protects one part of a value. A record can carry a
private identifier next to a public count. A variant can reveal information
by its choice of case even when both cases carry harmless data.

Build the trusted adapter as in [linked review](LINKED-REVIEW.md#run-one-question).
The adapter now also needs its sibling `linked_shapes.rs` file.
The CLI selects the structured projection from the policy version.
The default adapter protocol and the v1 scalar policy remain available.

## Select a leaf

Use absolute paths and a private scratch directory as in the build example.

```sh
D=scripts/graph_review
S="$PWD/benchmarks/cross-language-v1/ailang/ifc/structured.spx"
cat > "$SCRATCH/fields.json" <<'JSON'
{
  "schema": "semaprax.linked-batch-policy.v2",
  "policies": [
    {
      "schema": "semaprax.linked-policy.v2",
      "root": "ifc.root_pair_visible",
      "sources": [{"index": 0, "field": "ifc.pair.private_value"}],
      "sink": {"kind": "return"}
    },
    {
      "schema": "semaprax.linked-policy.v2",
      "root": "ifc.root_guard",
      "sources": [
        {"index": 0, "case": "ifc.choice.both", "field": "ifc.choice.both.left"},
        {"index": 0, "case": "ifc.choice.both", "field": "ifc.choice.both.right"},
        {"index": 0, "tag": true}
      ],
      "sink": {"kind": "argument", "function": "ifc.gate", "index": 0, "require_visit": true}
    }
  ]
}
JSON
set -- --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" --source "$S" --policy "$SCRATCH/fields.json"
"$PYTHON" -I -B "$D/linked_review.py" "$@" > "$SCRATCH/fields-full.json"
"$PYTHON" -I -B "$D/linked_review.py" "$@" --verify "$SCRATCH/fields-full.json" --max-bytes 512
```

Both commands exit 1. The first question clears the public field. The
second denies entry to the gate because the tag and the left payload
decide whether the gate runs. The right payload has no effect on entry.
The two rows in the batch brief are

```json
[["no_violation",1,[]],["deny",1,[[0,"control",1],[2,"control",1]]]]
```

In v2, the first number in each count is the **zero-based position in
the ordered sources list**. Multiple labels can select distinct fields of
the same input. A full finding identifies the same position in its
question. The second item identifies data or control dependence. The
third counts affected boundary visits. Keep the original questions with
the brief and retain the full receipt for witnesses.

A single policy also works as the entire file. Supply one to sixteen
distinct sources. Each uses the root parameter index and the selector
matching its type. Use the same selectors on the root return or the
specified argument of a named function.

| Value | Selector added to the source or sink |
|---|---|
| Scalar | No additional keys |
| Record field | `"field": "ifc.pair.visible"` |
| Variant tag | `"tag": true` |
| Variant payload | `"case": "ifc.choice.both", "field": "ifc.choice.both.right"` |

For two to eight levels, use an ordered `path` of those selectors. Each
component belongs to the type reached by the previous component. A tag
ends the path. For example, in the [nested fixture](../../benchmarks/cross-language-v1/ailang/ifc/nested.spx)
this question follows a field through a record, a variant payload and
two more records. Its answer reports control from the tag and data from
the public field.

```json
{
  "schema": "semaprax.linked-policy.v2",
  "root": "nested.select",
  "sources": [
    {"index": 0, "path": [{"field": "nested.envelope.state"}, {"tag": true}]},
    {"index": 0, "path": [
      {"field": "nested.envelope.state"},
      {"case": "nested.state.full", "field": "nested.state.full.item"},
      {"field": "nested.outer.inner"},
      {"field": "nested.inner.public"}
    ]}
  ],
  "sink": {"kind": "return", "require_visit": true}
}
```

The [matrix tool](LINKED-MATRIX.md) derives every leaf from checked
signatures. Use a single question to isolate one sensitive source.

Use explicit IDs including the case that owns a payload. A whole aggregate
is ambiguous and refused. An absent payload on a known different case
has zero visits. A possible payload includes control from the case choice.
For a named argument the reviewer also checks what controls entry to the
callee, even when the argument itself is constant.

Set `"require_visit": true` on a sink when the selected boundary must be
present. If it has zero visits, the entire invocation exits 2 without a
receipt. This also applies to an absent payload of a reachable call or
return. By default an unreachable sink can clear with zero visits. A visit
means the static analysis reached that boundary on a possible path.

## How the check works

- The adapter obtains type and field identities from validated HIR. It
  retains checked initializer order, field projections, immutable updates
  and payload bindings. Every initializer is evaluated for review before a
  later overwrite can replace its value.
- A call binds actual values independently for each application. An update
  preserves other fields. A branch joins fields by identity. Choosing
  between constructors of one known case cannot by itself change the tag.
- A variant match tracks the cases that can still reach each arm. A failed guard
  contributes control only to later alternatives for its own cases,
  including a wildcard. Entry into a later call outside that match
  remains independent of the guard unless a dependency reaches it.
- A scalar literal or group of literals contributes control from the
  subject. A whole-value binding carries data. A wildcard alone adds no
  subject dependency. Later arms conservatively include earlier failed
  tests and guards, even when two literal patterns cannot overlap.
- Both alternatives of an ordinary conditional are considered. Constant
  conditions, equal arms and correlated conditions can yield conservative
  denials. A denial identifies a potential dependency. It does not show
  that an observer can distinguish two executions.

## Coverage and limits

The [v1 bounds and replay rules](LINKED-REVIEW.md#batch-and-replay) apply.
Use v2 throughout a packet. In addition, the adapter records up to 4,096
eligible types and 50,000 distinct fields. Each type may have at most 64
cases and 64 total fields. Review caps per-question work on shapes at
50,000 units and includes it in the shared batch work bound. A malformed
question, stale receipt or insufficient budget refuses the whole operation
with exit 2 and no decision output. A clear review exits 0.

The profile covers explicitly identified monomorphic Copy records and
variants up to eight aggregate levels deep. A type is admitted only after
all of its children. The adapter lists each non-scalar field in its owner's
`field_types` map. Other fields are scalar. Scalar matches accept at most
64 arms and 64 literals per alternative group. The compiler's
[match restrictions](../../docs/RFC-0002-ALGEBRAIC-DATA.md) still apply.
Select a scalar in the match and build a record or variant with `if`.
Record invariants, owned fields, open generics, mutation, variant
or-patterns, record patterns and recursive calls remain outside review.
Existing compiler admission rules continue to govern Projects and private
function values. There is no inferred label policy, ambient permission,
language-wide enforcement or machine-code guarantee.

Run the focused tests with the compiler adapter and scratch environment
from the [build instructions](LINKED-REVIEW.md#run-one-question).

```sh
"$PYTHON" -I -B -m unittest discover -s scripts/graph_review -p 'test_linked_*.py'
```

[Review XXIII](../../docs/AILANG-TWENTY-THIRD-REVIEW.md) compares release
checks and includes an independent interpreter experiment.
