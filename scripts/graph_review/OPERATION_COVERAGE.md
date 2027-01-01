# Compare contract encodings with checked execution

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

## Text, vector and map operations

[`operation_data.py`](operation_data.py) checks concrete data operations
separately. It discovers builtin IDs in the record text, borrowed vector lookup
and map encoders and requires a returning example for each. The module checks
both integer and UTF-8 map keys. It binds the interpreter trace to the same
source, revision and function used to generate solver inputs.

```sh
"$PYTHON" -B scripts/graph_review/operation_data.py --inventory
"$PYTHON" -B scripts/graph_review/operation_data.py --compiler "$SPX" --native "$CLANG" --wasm "$NODE"
"$PYTHON" -B scripts/graph_review/operation_data.py --compiler "$SPX" --only split-byte
```

The observation is a signed integer or a predicate encoded as 0 or 1. Cases
include empty inputs, an embedded zero, combining marks, four-byte characters,
overlapping search, skipped reads, duplicate inserts and exhausted capacity.
Each failing case has a body fault. For text operations the encoder supplies
the ordered guards and adapter codes. For collections the checker maps safety
conditions to the corresponding vector or map operation's status. It compares
the selected domain and code with the interpreter.

Two ASCII probes, `slice-twice` and `slice-lazy-second`, also check the source
column of a range error. Each has two identical failing slices. The first
probe evaluates both operands eagerly until a failure. The second skips the
first slice. The checker records the active graph call when the encoder
emits each guard. It maps the selected identity to the corresponding lexical
column, then replays just that probe with `run` and checks the reported
function, status and source position. Other data probes compare statuses
without resolving ties between identical failures.

The `rows` output identifies each case by name. An inconclusive or disagreeing
row includes a standalone source example. Use its name with `--only` to
regenerate the example from the checked-in table. A report cannot inject source
into replay. Native and Wasm each exercise a successful representative of
each family. Optional host paths must point to trusted executables.

## Floating-point operations

```sh
"$PYTHON" -B scripts/graph_review/operation_floats.py --inventory
"$PYTHON" -B scripts/graph_review/operation_floats.py --compiler "$SPX" --native "$CLANG" --wasm "$NODE"
"$PYTHON" -B scripts/graph_review/operation_floats.py --compiler "$SPX" --only nan-first
```

The inventory probes `float_terms.term` with typed operands and requires a
row for each accepted operator and builtin signature. A change to the lowerer
or its admission wrapper requires review of the inventory, exclusions and
source digests in `encoder_inventory.py`. The live check verifies the outer
operation in each checked graph before lowering it. These are closed
expressions, including integer and Boolean subexpressions supported by this
lowerer. Function signature admission and tuple laws are outside this check.

The interpreter comparison preserves IEEE bits including the sign of zero.
NaNs compare by class. Guarded conversions compare the first selected status
and the exact call column. Cases include two identical NaN failures on one
line, out-of-range operands in either order and a lazy expression that skips
the first of two identical calls. Use `--only lazy-second` to replay the last.

The pinned lowerer emits guard and code pairs. A test collector reads the
emitting expression ID from the active Python frame and maps calls in lexical
order to the generated ASCII function line. Missing frame support or changed
emitter shape makes this check incomplete. For expected failures, a separate
plain `run` calls the same function in a one-row module. The check requires
the status from `interpret`, the function ID and a source location on line 2,
then compares the one-based column with the solver selection. This expression
check is specific to the floating-point interpreter lane.

The native and Wasm representatives use an integer entry point. Predicates
observe the expected float, with reciprocal sign for zero and self-inequality
for NaN. Integer conversions return the integer or propagate the fault.
The host paths are optional. A report without one of them supplies no
evidence for that host. Use `--only` with a case name to replay one example.

## Tuple field operations

```sh
"$PYTHON" -B scripts/graph_review/operation_tuples.py --inventory
"$PYTHON" -B scripts/graph_review/operation_tuples.py --compiler "$SPX" --native "$CLANG" --wasm "$NODE"
"$PYTHON" -B scripts/graph_review/operation_tuples.py --compiler "$SPX" --only i32-add-over
```

The [tuple probe](operation_tuples.py) offers every unary and binary operator
in the scalar inventory to the record lowerer for each allowed tuple field
type. The inventory requires at least one successful case per admitted
signature, and separate overflow cases for integer addition, subtraction and
multiplication. It lists the reason for each refused combination. A change to
either encoder file invalidates its review digest.

Each closed input constructs a pair, applies an operation to projections and
constructs a result with two to four fields. The solver predicts every field
in order. The interpreter independently checks all projected fields against
the same fixed expectations using a scalar return flag. An unexpected zero
fails even if both sides return it. For overflow the check compares the
selected arithmetic status instead. This exercises the tuple field lowerer
outside text mode. It does not exercise every function signature, branch
merge or possible field combination.

The focused macOS run covered 69 signatures with 181 interpreter cases,
plus ten cases each for native and Web Wasm. They include signed extrema,
unsigned underflow, Unicode scalars, both Boolean inputs, negative zero and
NaN by class. [Controls](test_operation_tuples.py) detect a missing normal
or overflow row, a new operator, a changed encoder and subtraction replaced
by addition. Each divergent row carries a standalone example and the name
to pass to `--only`. On macOS use the SDK-selecting `/usr/bin/clang` as
the native host in the restricted environment.

## Branches and record patterns

[`operation_joins.py`](operation_joins.py) lowers each checked function with
a symbolic boolean parameter. Only after both branches have been encoded
does the solver bind the parameter to the literal used by the interpreter.
This exercises the tuple field merge that a constant condition would skip.

```sh
"$PYTHON" -B scripts/graph_review/operation_joins.py --inventory
"$PYTHON" -B scripts/graph_review/operation_joins.py --compiler "$SPX" --native "$CLANG" --wasm "$NODE"
"$PYTHON" -B scripts/graph_review/operation_joins.py --compiler "$SPX" --only option-payload-no
```

The inventory requires both paths of 17 cases. These include the eight
admitted scalar types in a tuple, both tags of each modeled Option type,
two present values with different payloads, and two texts of equal byte
length with different bytes. A flat record is read by projection and by
pattern binding. In the two overflow probes the unselected path must leave
the result intact. Each observation has an independent expected integer
or arithmetic status. A negative control swaps the payloads under the same
tag and requires a standalone disagreement. Eight examples run on each
requested backend. These are bounded observations of the returned fields,
without a claim about all record layouts or arbitrary symbolic inputs.

## Limits

- The scalar, floating-point, tuple and data inventories cover different parts of the
  encoders. Data rows cover builtin IDs for the listed types and handpicked
  boundary values. They do not enumerate every expression or minimize new
  counterexamples. Other record operations, quantified lists, variants,
  folds and induction need separate coverage.
- Encoders are found by naming and import convention. One that follows neither
  is not detected.
- Operators are read from comparisons and dispatch tables on the encoder's
  conventional names. Language builtins that no encoder mentions are not listed.
- Branch coverage is by line. It does not separate conditional expressions
  within one line, and it does not show that a branch is correct.
- The scalar solver gives definedness and a site. The code is
  checked between the replay evaluator and execution.
- Only the floating-point conversion and paired slice interpreter checks
  distinguish individual sites within a function body for identical statuses.
- Backend lanes do not compare failure sites or rerun every boundary value.

## Tests

```sh
"$PYTHON" -B scripts/graph_review/test_operation_coverage.py
"$PYTHON" -B scripts/graph_review/test_operation_data.py
"$PYTHON" -B scripts/graph_review/test_operation_floats.py
"$PYTHON" -B scripts/graph_review/test_operation_tuples.py
"$PYTHON" -B scripts/graph_review/test_operation_joins.py
```

Without `SPX` this runs the offline controls: a missing row, a stale row, a new
operator, wrong values, wrong definedness and the status decoders. Set an
absolute `SPX` for the full interpreter run, reduction and replay of a
deliberately wrong encoding. Set `CLANG` and `NODE` too for the backend cases.
