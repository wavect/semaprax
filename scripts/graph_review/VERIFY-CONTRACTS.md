# Verify a module with calls, recursion or local variants

[verify_contracts.py](verify_contracts.py) checks every explicit function
and concrete generic instance of a supported module. It runs the compiler
on private copies, uses the resulting typed graph to construct Z3
obligations and emits a single read-only report. Use it when code calls
a helper, contains a recursive group or selects among tagged alternatives.

## A checked example

In [the example](variant-contract.spx), zero constructs `Choice::None`.
A nonzero argument constructs `Choice::Some` with that value. A guard
selects the first arm for negative payloads. The function promises to
return its argument for every signed 64-bit input. Both this function
and its caller must pass.

Use an absolute trusted compiler path in `SPX`, an absolute path in
`PYTHON` to an isolated environment with `z3-solver==5.5.0.0` and an existing private
directory in `TMPDIR`. The command does not install dependencies. From
the repository root run the following separately.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/variant-contract.spx"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" > "$TMPDIR/choice.json"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" \
  --verify "$TMPDIR/choice.json" --compact --max-bytes 2048
```

Replace `if n < 0 => n` with `if n < 0 => 0` in a private copy. The old
receipt must be refused. A fresh check should exit 3 with a negative input
and a replayed postcondition failure for `choice.step`.

## What the proof covers

- Acyclic modules use [bounded direct call expansion](CALL_PROOF.md).
  The checker expands argument evaluation, preconditions, body and
  postconditions. Concrete generic instances use the existing call profile.
- Recursive modules use [simultaneous induction](INDUCTION.md), including
  checks for strict descent and closure over each recursive group. A
  nondecreasing argument can block this proof without demonstrating
  nontermination. The checker selects its engine from the checked call
  graph before solving and never retries an inconclusive proof under a
  weaker rule.
- Both engines use signed 64-bit bitvectors for `i64` and typed booleans.
  Division truncates toward zero and remainder follows the dividend's
  sign. Both operations check zero divisors and the minimum integer with
  divisor minus one. Only executed operands and branches need to be safe.
- A [variant translation](variant_terms.py) runs on ordinary Copy variants
  with `i64` or `bool` payloads. Function signatures remain scalar. A
  constructor or nested conditional selects one leaf exactly once. Each
  field of that leaf is evaluated in order even if the match ignores it.
  Other leaves' payload expressions cannot execute. Each case tests the
  selected leaf against its own constructors. Arm bindings use checked
  field and local identities. A guard is reachable only after its pattern
  matches. Failed guards fall through in source order. The translator
  checks unguarded coverage independently and rejects missing cases.
- A direct counterexample must reproduce on the original input and a
  fresh compiler-checked wrapper with a matching contract trace. Generic
  and recursive evidence follow their respective engine rules. Graph,
  source, compiler, solver library, Python bindings and review tools are
  bound into the full report.

## Limits and result handling

There are at most 32 callable/template rows and 128 obligations. Variant
translation admits up to 16 cases, 16 fields per case, 16 constructor leaves
per selection and 32 arms per match. The existing scalar expression,
expansion, interpreter and solver limits also apply. The local variant
profile handles immutable aliases, constructor branches with no preliminary
statements, whole case patterns with named scalar bindings, wildcards,
guards and scalar match results. Owned payloads, generic or recursive
variant types, variant parameters and returns, and or-patterns are outside
this profile.

| Exit | Result | Interpretation |
| --- | --- | --- |
| 0 | `proved` | All selected function obligations hold within the graph model |
| 2 | Refusal | Invalid input, stale evidence, tool drift, unsupported shape or insufficient output budget. No partial output |
| 3 | `refuted` | A concrete checked failure with replay evidence |
| 4 | `incomplete` | An unsupported obligation, solver limit, missing guarantee, empty domain or unresolved induction obligation prevented proof |

The full schema is `semaprax.graph-contract-check.v1`.
`--verify` regenerates the entire report before comparing exact bytes.
`--compact` emits `semaprax.compact-graph-contract-check.v1` with the full
digest and the selected engine's compact rows. It cannot replace a full
receipt. The [live tests](test_verify_contracts.py) exercise proofs,
arithmetic failures, recursive counterexamples, stale evidence and
unsupported inputs.

This optional checker trusts the compiler graph, symbolic translation
and Z3. It supplies no production certificate and proves no finite runtime
fuel or stack budget. The compiler's [Bounded SMT Discharge v1](../../docs/SMT-DISCHARGE-V1.md)
and assurance manifest retain their original linear-arithmetic admission
rules. Neither execution guards nor source files change.
