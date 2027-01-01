# Check every scalar contract encoding against execution

A contract proof trusts the translation from checked source to solver terms.
This tool looks for operations whose translation has no concrete test, and for
inputs where the translation and the program differ. Agreement holds for the
inputs that ran. It does not establish soundness.

## Run it

Use a Python with `z3-solver`. The inventory needs no compiler:

```sh
"$PYTHON" -B scripts/graph_review/operation_coverage.py --inventory
```

Compare all rows with the interpreter, using an absolute compiler path:

```sh
"$PYTHON" -B scripts/graph_review/operation_coverage.py --compiler "$SPX" > "$TMPDIR/ops.json"
```

Add `--native "$CLANG"`, `--wasm "$NODE"` or both for backend representatives.
`--only 'binary:/:i64'` selects forms by ID substring and can be repeated.
Run only trusted tools; built programs have the operator's permissions.

| Exit | Meaning |
| --- | --- |
| 0 | All requested rows agree. `selection_agreed` marks a run with `--only` |
| 1 | At least one disagreement |
| 2 | Invalid options, tools, report or trace binding |
| 3 | Incomplete: a missing row, unreached branch, or a case without a result |

## What the inventory covers

The covered encoders are [`body_terms.py`](body_terms.py) and
[`call_terms.py`](call_terms.py): `i64`, `i32`, `u8`, `usize` and `bool`
literals, places, bindings, conditionals, calls, operators, integer
conversions and signed word builtins.

[`operation_inventory.py`](operation_inventory.py) reads the operator, kind and
type names from the encoder source and offers every combination to the encoder.
The check fails in each of these cases:

- An accepted combination has no concrete row, or a row is no longer accepted.
- A rejected combination has no stated reason.
- The source compares against an expression kind or builtin that is unclassified.
- A module that imports Z3, ends in `_terms` or defines a lowering class is
  listed neither as covered nor as excluded.

`unsupported` in the report groups rejected combinations by reason.
`excluded_encoders` gives a reason for each encoder outside this tool.

To add an operation, add a `Form` with boundary values. Add its key to
`FAULTING` if it can fail. A new fast path in the encoder also needs a form
that reaches it: a full run lists any return or branch of the scalar lowerers
that no row executed in `unreached_branches`.

## What is compared

Each case is a zero-argument function in checked source. Z3 solves the ground
terms from the production lowerer. The result is compared with a bound
[contract trace](../../docs/INTERPRETER-V1.md#optional-contract-trace):

- The exact value. An unsigned 64-bit result travels as its signed bit pattern.
- Whether evaluation is defined.
- The first failing site: a `requires` or `ensures` clause by index, or the body.

The verifier's replay evaluator ([`call_eval.py`](call_eval.py)) must give the
same value, clause events and full failure status. Rows include signed
extrema, division and remainder signs, narrowing, shift counts, lazy operands,
eager bindings and fault order. Every operation needs a returning case, and
those in `FAULTING` also need a failing one. See `outcome_gaps`.

For each operation the backend lanes run one agreed returning case and, where
there is one, one agreed failing case. They compare the value or the status
domain and code. The native lane requests [native-status-v1](../../docs/CLI-GUIDE.md)
and requires the selected numeric status, exit and ordinary diagnostic to agree.
A human message such as `invalid division` alone cannot distinguish division
by zero from signed overflow. `coverage` counts statuses by operation and target.

`unknown`, `timeout`, `rejected` (the compiler refused the source),
`unsupported` (the encoder or graph admission refused it) and `malformed` are
separate statuses. None counts as agreement. Interpreter fuel or depth
exhaustion is a `timeout`.

## Replay a disagreement

Each entry in `disagreements` has reduced values, the original values, the
exact source and the function ID. Reduction is a bounded greedy search, so a
smaller input can exist. Replay against the same or a repaired encoder:

```sh
"$PYTHON" -B scripts/graph_review/operation_coverage.py --compiler "$SPX" --replay "$TMPDIR/ops.json"
```

Exit 0 means the recorded inputs now agree. Supply the Clang or Node path again
for a native or Wasm entry. Replay refuses a report whose form has changed.
You can also save `source` as `case.spx` and run
`semaprax interpret case.spx --function ops.case.c0 --contract-trace`.

## Limits

- Text, list, map, record, variant, float, fold and induction encoders are
  excluded. Empty data, UTF-8 boundaries and out-of-range access belong to
  those encoders and are **not** checked here.
- Encoders are found by naming and import convention. One that follows neither
  is not detected.
- Operators are read from comparisons and dispatch tables on the encoder's
  conventional names. Language builtins that no encoder mentions are not listed.
- Branch coverage is by line. It does not separate conditional expressions
  within one line, and it does not show that a branch is correct.
- The solver gives definedness and a site, not an arithmetic code. The code is
  checked between the replay evaluator and execution.
- The site inside a function body is not resolved to one expression.
- Backend lanes do not compare failure sites or rerun every boundary value.

## Tests

```sh
"$PYTHON" -B scripts/graph_review/test_operation_coverage.py
```

Without `SPX` this runs the offline controls: a missing row, a stale row, a new
operator, wrong values, wrong definedness and the status decoders. Set an
absolute `SPX` for the full interpreter run, reduction and replay of a
deliberately wrong encoding. Set `CLANG` and `NODE` too for the backend cases.
