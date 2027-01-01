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

The `semaprax.operation-inventory.v1` report checks ten row sets without
executing a program. Each entry under `families` gives the number of cases
and the underlying inventory. The top-level `problems` list names the family
of each finding. A missing row, a stale backend representative or an
unregistered `operation_*.py` file makes the command exit 3. File discovery
does not import unregistered runners.

| Family | Rows | What a row exercises |
| --- | ---: | --- |
| scalar | 929 | A scalar expression or call with concrete arguments |
| data | 52 | A text, vector or map operation |
| map_scalars | 119 | A scalar operation in the map encoder |
| lists | 129 | A text or integer list operation, including sorting |
| floats | 77 | A floating-point expression or conversion |
| tuples | 181 | A typed tuple field operator |
| joins | 34 | One side of a branch or a record observation |
| variants | 73 | A local Copy variant operation |
| folds | 83 | A counted loop or a comparison of its result |
| induction | 16 | A recursive scalar or Copy variant entry with fixed arguments |

These 1,693 rows count available inputs. The families overlap in the
operations they use. A complete inventory says nothing about whether those
inputs have run on a particular toolchain. Each section below gives the
separate execution command and exclusions.

Compare the scalar rows with the interpreter, using an absolute compiler path:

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

## What the scalar inventory covers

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

Under `families.scalar.inventory`, `unsupported` groups rejected combinations
by reason. `excluded_encoders` covers modules outside the scalar pass,
including those exercised by other families.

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

The record probes include signed conversion to `usize`, Unicode ordinal
access and suffix comparison. The compiler-generated ordinal helper is
authenticated against a reference in its own text-only snapshot.

A disagreement records the original input and a smaller reproduction where
one was found. The checker tries up to 32 changes on the interpreter or six
on a backend. It shortens text and vectors and simplifies map keys and
values. It keeps a reduction only when the original target disagrees in the
same result or failure category. Timeouts and changes in the first failing
operation are recorded separately. A probe budget can end before a local
minimum. Replay reconstructs the inputs from the selected rows and candidate
indices, then compares them to the receipt before executing any case.

```sh
"$PYTHON" -B scripts/graph_review/operation_data.py --compiler "$SPX" --replay report.json
```

## Scalar operations inside map expressions

[`operation_map_scalars.py`](operation_map_scalars.py) offers typed operations
to the production map encoder. It requires a returning example for each
of 24 admitted signatures and an overflow example for each of five fallible
signatures. A changed encoder digest calls for a review of the inventory.
The checker compares Z3 with the interpreter and checks a separate expected
answer computed with Python integers and comparisons. The cases include
signed and unsigned extremes, UTF-8 keys, short-circuit evaluation and
pairs of failures where the first determines the status.

```sh
"$PYTHON" -B scripts/graph_review/operation_map_scalars.py --inventory
"$PYTHON" -B scripts/graph_review/operation_map_scalars.py --compiler "$SPX" --native "$CLANG" --wasm "$NODE"
"$PYTHON" -B scripts/graph_review/operation_map_scalars.py --compiler "$SPX" --replay report.json
```

Native C and Web Wasm each run eight representatives including arithmetic
failures. Map-specific failure codes are checked on the interpreter only.
Integer and Boolean disagreements get up to 24 interpreter or six backend
reduction attempts. String inputs stay fixed. Replay checks the typed inputs
and rendered source against the trusted form before executing the case.

## Text and integer list operations

```sh
"$PYTHON" -B scripts/graph_review/operation_lists.py --inventory
"$PYTHON" -B scripts/graph_review/operation_lists.py --compiler "$SPX" --native "$CLANG" --wasm "$NODE"
"$PYTHON" -B scripts/graph_review/operation_lists.py --compiler "$SPX" --only sort-mixed-0
```

[The list checker](operation_lists.py) probes the two list encoders and
compares 40 operation keys with checked execution and independent answers.
The cases include empty vectors, text predicates, bounds errors, unsigned
underflow and sorting up to eight signed integers. For each observed sort
position the solver must exclude a second answer. The sort profile checks
the isolated declarations. The execution driver must preserve the sort body
and the entire copy helper, allowing the additional empty loan plan emitted
for the driver. Five cases also run on each requested backend.

On a solver disagreement the checker tries up to 24 smaller inputs on the
interpreter or six on the affected backend. It preserves the failure category.
An independent expected answer applies only to its original input.
`--replay REPORT` reconstructs trusted cases from reduction steps and rejects
altered source before execution. [Controls](test_operation_lists.py) remove
rows, substitute containment for a prefix test and disable sorting.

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

For a disagreement the checker tries simpler literals, with a limit of 32
interpreter probes or six backend probes. It distinguishes signed zeros and
subnormal results. Use `--replay REPORT` to recheck the reduced input against
the trusted fixture on its original target.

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
to pass to `--only`. The reducer tries shorter checked fixtures for the same
operation and keeps matching outcomes. Use `--replay REPORT` to rerun the
chosen fixture. On macOS use the SDK-selecting `/usr/bin/clang` as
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
tag and requires a standalone disagreement. The checker also tries a smaller
fixture with the same branch choice. `--replay REPORT` checks both source
forms against the fixed fixtures before running the selected one.
Eight examples run on each
requested backend. These are bounded observations of the returned fields,
without a claim about all record layouts or arbitrary symbolic inputs.

## Local variants

[`operation_variants.py`](operation_variants.py) offers expression,
constructor, payload and pattern shapes to the local Copy variant encoder.
It checks that each row contains its advertised operation before expansion
and measures which encoder branches are reached during expansion. Changes
to the encoder also require a digest review.

The 73 checked cases cover 22 operations. They include mixed boolean and
integer payloads, discarded payloads that can fault, alternatives, guard
fallthrough, and matches in preconditions and postconditions. The interpreter
runs the original source. Both the solver and the concrete verifier evaluator
use the expanded graph. A separate fixed result or status for each row can
catch an error shared by those two engines. Eight rows also run on each
requested backend. Three other checked programs must be reported separately
as unsupported by this encoder. They use an `i32` payload, a prelude Option
or a match that produces a constructor.

```sh
"$PYTHON" -B scripts/graph_review/operation_variants.py --inventory
"$PYTHON" -B scripts/graph_review/operation_variants.py --compiler "$SPX" --native "$CLANG" --wasm "$NODE"
"$PYTHON" -B scripts/graph_review/operation_variants.py --compiler "$SPX" --only discarded-0
```

## Counted arithmetic folds

[`operation_folds.py`](operation_folds.py) compares a loop summary against
the verifier's concrete loop replay, the interpreter and a direct Python
calculation. It probes the five operator positions in the loop, fixed
counts and runtime counts with constant or symbolic arguments, a fixed
increment or the changing counter, and power-of-two or general moduli. It
also checks the comparison shortcuts for a known residue interval. Changes
to recognized shapes, branch conditions and the operation vocabulary need
review. Editing an expression without changing those properties can still
escape the static check.

The 83 checked cases include zero iterations, a summary product wider than
64 bits, a sum at the signed limit, invalid inputs and false postconditions.
Eight representatives run on each requested backend. Successful examples
take at most 33 iterations. The out-of-range count must fail before entering
the loop. The check makes no claim about execution of long folds.

```sh
"$PYTHON" -B scripts/graph_review/operation_folds.py --inventory
"$PYTHON" -B scripts/graph_review/operation_folds.py --compiler "$SPX" --native "$CLANG" --wasm "$NODE"
"$PYTHON" -B scripts/graph_review/operation_folds.py --compiler "$SPX" --only literal-wide
```

Both checkers accept `--replay REPORT` with the same compiler and any hosts
needed by the disagreements. Each regenerates the source from a named
fixture and typed arguments and checks the recorded source before execution.
The variant checker tries up to 16 smaller argument pairs for an interpreter
disagreement with the verifier. The fold checker tries up to 24 smaller
seed and count pairs for the interpreter and six for a backend. Reductions
are greedy and preserve the fixture shape.

## Recursive contracts

[`operation_induction.py`](operation_induction.py) runs the production
contract verifier and the interpreter on each generated module. The scalar
cases include mutual calls, a two-component rank and a lazy operand that
would violate a precondition if it ran. The Copy variant cases use the
grid traversal. For each profile the report lists modeled edges, visits,
skipped calls, solver limits and verifier files. The checker compares the
model with concrete frames and checks refutations against the failing entry.
It also requires the verifier to refuse a receipt with a changed source hash.

Use absolute paths to trusted tools and an existing private scratch
directory. To check a pair of rows add `--only down-step --only grid-step`
to the first run. Replay regenerates the selected programs from local
fixtures, checks their receipts and requires the complete report to match.

```sh
runner=scripts/graph_review/operation_induction.py
"$PYTHON" -IB "$runner" --compiler "$SPX" --scratch "$SSD_TMP" \
  --native "$CLANG" --wasm "$NODE" > "$SSD_TMP/induction.json"
"$PYTHON" -IB "$runner" --compiler "$SPX" --scratch "$SSD_TMP" \
  --native "$CLANG" --wasm "$NODE" --replay "$SSD_TMP/induction.json"
```

A rejected descent leaves a proof incomplete even if a particular input
returns. The deliberately nonterminating countdown runs only in the
bounded evaluator and interpreter. Exhausting fuel or call depth gives
no counterexample. Concrete samples cannot prove termination or the
soundness of an induction rule. The evaluator reports the function,
phase, clause and call path. The interpreter reports clause events and
only a status for body faults. The compiled targets expose failure status
only. See `inventory.unsupported` for assumptions and untested shapes.

The [macOS arm64 report](../../benchmarks/cross-language-v1/vera/operation-induction-macos-arm64.json)
pins the optimized compiler, Clang, Node, verifier tools and fixture
sources. Its 12 scalar and four variant modules gave eight proofs, five
replayed refutations and three incomplete proofs. Eleven scalar and four
variant entries agreed across all three targets. The remaining scalar
entry reached its interpreter limit. The entire report replayed byte for
byte with the pinned binaries. Regenerate it locally before replaying
with a different compiler.

## Limits

- The scalar, floating-point, tuple and data inventories cover different parts of the
  encoders. Data rows cover builtin IDs for the listed types and handpicked
  boundary values. They do not enumerate every expression. Ground list cases
  do not test general quantified laws. Other record operations, calls with
  variant arguments outside the tested profiles and owned variants need separate coverage.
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
"$PYTHON" -B scripts/graph_review/test_operation_map_scalars.py
"$PYTHON" -B scripts/graph_review/test_operation_lists.py
"$PYTHON" -B scripts/graph_review/test_operation_floats.py
"$PYTHON" -B scripts/graph_review/test_operation_tuples.py
"$PYTHON" -B scripts/graph_review/test_operation_joins.py
"$PYTHON" -B scripts/graph_review/test_operation_variants.py
"$PYTHON" -B scripts/graph_review/test_operation_folds.py
"$PYTHON" -B scripts/graph_review/test_operation_induction.py
```

Without `SPX` this runs the offline controls: a missing row, a stale row, a new
operator, wrong values, wrong definedness and the status decoders. Set an
absolute `SPX` for the full interpreter run, reduction and replay of a
deliberately wrong encoding. Set `CLANG` and `NODE` too for the backend cases.
