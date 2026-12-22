# Check an owned String variant match

[owned_variants.py](owned_variants.py) checks one selected function against
its postcondition over **every Boolean input tuple**. It uses a fresh module
graph and asks the compiler's internal String interpreter to replay every
tuple. This opt-in profile is separate from the [Copy variant and call
verifier](VERIFY-CONTRACTS.md). It needs Python 3.11 or later and a trusted
compiler. It does not use a solver.

## Reproduce the check

Set `SPX` to an absolute compiler path and `TMPDIR` to a private absolute
scratch directory. From the repository root run each command separately.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --root text.width
python3 -I -B "$D/owned_variants.py" "$@" --source "$D/owned_variant.spx" > "$TMPDIR/width.json"
python3 -I -B "$D/owned_variants.py" "$@" --source "$D/owned_variant.spx" --verify "$TMPDIR/width.json"
sed 's/wide { 2 }/wide { 1 }/' "$D/owned_variant.spx" > "$TMPDIR/wrong.spx"
python3 -I -B "$D/owned_variants.py" "$@" --source "$TMPDIR/wrong.spx"
```

[The example](owned_variant.spx) returns zero for an empty choice. Its
other case stores the String `x` or `λ` and an integer marker. Only `λ`
selects the byte-length operation. The four results in parameter order
are 0, 0, 1 and 2. The edited postcondition promises 1 for the last tuple.
`main` never calls that input. The final command should exit 3 with
`args` equal to `[true,true]`, active case `text.text`, field `text.value`
equal to `λ`, and the interpreter's contract failure code 2.

## Scope of the proof

- The module must have explicit persistent declaration identities, one
  monomorphic variant, the selected function and at most its ordinary
  entrypoint. A separate entrypoint is outside the proof. Module permits
  and function effects are refused.
- The selected function takes zero through four Boolean arguments and
  returns `i64` or `bool`. It must have no preconditions and exactly one
  postcondition. There are no calls to user functions.
- A single owned local selects direct constructors, optionally through
  nested conditionals. At least one case must carry a direct owned String.
  The other supported field types are `i64` and `bool`. There are at most
  16 cases and 16 fields per case.
- A final `match own` must bind every field in one unguarded pattern per
  case. Only the active constructor's fields are evaluated, in graph
  order. The selected arm reads them through checked field and binding
  IDs. Inactive fields have no values. Borrowed matches, aliases, moves
  between locals, projections, nested aggregates and String results are
  outside this profile.
- Expressions support literals, direct reads, equality and inequality,
  conditionals, empty-statement blocks, `string_len` in UTF-8 bytes and
  `string_len_chars` in Unicode scalar values. Admission visits both
  branches before any replay. It bounds literals at 4,096 UTF-8 bytes
  each and constructor, arm and predicate expressions together at 512
  nodes. Unsupported expressions in unreachable branches also refuse.

## Evidence and trust

Exit 0 means every input passed. Exit 3 requires a graph-predicted false
postcondition and the corresponding normalized interpreter failure.
There is exactly one predicate that can fail in this profile. A failing
row's `result` is the evaluator's provisional value. The interpreter
publishes only the failure status. Successful rows must agree on exact
scalar type and value. Each replay checks the envelope digest, source
bytes, revision, function and arguments. Any disagreement, unsupported
shape, stale receipt or runtime limit refuses with exit 2 and no report.

The full receipt binds source, raw graph, compiler and review scripts.
`--verify` recomputes all evidence and compares the exact receipt bytes.
The receipt exposes active payload values and should stay private.
It conveys no authority. See the [review threat model](THREAT_MODEL.md).

This check trusts the compiler's graph, type and ownership verification,
String semantics, cleanup planning and interpreter. It checks the local
cleanup slot's case and field order and the `core.string.drop` lifecycle
against the declared layout. It does not replay cleanup transitions or
establish allocation, destruction, runtime budget, native or Wasm
correctness. See [owned String variants](../../docs/OWNED-STRING-VARIANTS-V1.md)
and [internal String interpretation](../../docs/INTERPRETER-INTERNAL-STRINGS-V1.md).

Run the focused tests from `scripts/graph_review` with `SPX` exported.

```sh
python3 -B -m unittest test_owned_variants
```
