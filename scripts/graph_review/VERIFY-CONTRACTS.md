# Verify a module with calls, recursion or Copy variants

[verify_contracts.py](verify_contracts.py) checks every explicit function
and concrete generic instance of a supported module. It runs the compiler
on private copies, uses the resulting typed graph to construct Z3
obligations and emits a single read-only report. Use it when code calls
a helper, contains a recursive group or selects among tagged alternatives.

To check [bounded countdowns and their callers](#bounded-affine-loops),
use the same command with a scalar module. For a contract-free root, use
the separate [arithmetic checker](FOLD-PROOF.md) over its stated interval.

For a Web application without a `main`, [verify named row actions](VERIFY-ACTIONS.md).
That checker reports the selected action guarantees and result uniqueness.
It does not issue a whole-module verdict.

## Use the compiler command

Choose an absolute, trusted Python executable with `z3-solver==5.5.0.0`
as `PYTHON` and an existing, private directory as `TMPDIR`. Keep both
stable for the duration of a run. On macOS arm64 the compiler can
[install the solver from a pinned wheel](../../docs/SOLVER-SETUP.md). From the repository root, run these
commands separately.

```sh
set -- verify --contracts scripts/graph_review/variant-contract.spx --solver "$PYTHON" --scratch "$TMPDIR"
semaprax "$@"
semaprax "$@" --full > "$TMPDIR/choice.json"
semaprax "$@" --replay "$TMPDIR/choice.json"
```

The first command after setup prints the summary. Save the full report
to a fresh file for review. Replay regenerates the full report and compares
every byte, including the tool identities, before printing the summary.
The compiler embeds the checker modules and invokes the chosen Python
with isolated imports. It uses its own executable to obtain the checked
graph and replay supported counterexamples. There are no downloads.
The selected Python and Z3 run with your operating system privileges.

The compiler selects the [map profile](#verify-map-lookups-and-updates) for
typed map operations and the [bounded list profile](#verify-bounded-lists) for
quantified vector results. [Fallback lookup](#verify-list-lookup) has its own
scalar-result profile. Other modules with records or quantified clauses
use the record profile. Remaining modules use the ordinary graph checker. Read
`scope.excluded` for uncontracted functions outside the record proof.
Each summary row names a function, its status and any reported reason.
An unsupported declaration can leave other functions in the same module
unverified. Exit 0 means proved in scope, 3 means refuted and 4 means
incomplete. Exit 2 reports a refusal such as a tool error or stale receipt.
None of these results certifies runtime resource bounds. Use the individual
commands below for specialized induction, uniqueness or batch options.

### Check whether contracts reject known bugs

A correct implementation can pass verification even when its postcondition
leaves room for an incorrect answer. Use `--faults` to replace one body
at a time on private copies. For example, save this as `pick.spx`.

```semaprax
module faults;
@id("faults.pick") fn pick(x:i64)->i64
    requires x >= 0
    ensures result == x
{ x }
@id("faults.main") fn main()->i64 ensures result == 0 { 0 }
```

Save the following as `faults.json`. The two deliberate faults cover both
functions. The third edit is an equivalent control.

```json
{
  "schema": "semaprax.contract-faults.v1",
  "faults": [
    {"name":"zero", "target":"faults.pick", "before":"{ x }", "after":"{ 0 }"},
    {"name":"one", "target":"faults.main", "before":"{ 0 }", "after":"{ 1 }"},
    {"name":"identity", "target":"faults.pick", "before":"{ x }", "after":"{ x + 0 }",
     "equivalent":"Adding zero preserves every admitted input."}
  ]
}
```

```sh
set -- verify --contracts pick.spx --solver "$PYTHON" --scratch "$TMPDIR" \
    --faults faults.json --strict-coverage
semaprax "$@" --full > "$TMPDIR/trials.json"
semaprax "$@" --replay "$TMPDIR/trials.json"
```

Replace `ensures result == x` with `ensures result >= 0` in the example and
run a fresh check. Returning zero now survives. The full report includes
an input where the two results differ and the interpreter receipts for
both executions. The baseline still proves. The fault check exits 4.

For a locked project, pass `semaprax.toml` as the source. Select a
[body by ID](#choose-a-body-by-stable-id) or match the exact `source` text from `verify --contract-source semaprax.toml`, including
whitespace and any disambiguated names. Use the provider's persistent
declaration ID. Every trial starts from the same checked projection.
The compiler rechecks the held inputs and the lock before releasing the
report. Treat projections, manifests and reports as sensitive.

| Trial status | Evidence |
| --- | --- |
| `rejected` | A checked interpreter trace reproduces a failed contract. Inspect `root`, `obligation.args` and `obligation.replay` for the caller, input and actual failing clause. |
| `survived` | The candidate proves and the interpreter confirms different returns for a solver-selected input. |
| `equivalent` | Both versions prove and no different normal return exists on the modeled input domain. |
| `invalid` | The compiler refused the edit, it changed another declaration or interface, or it targeted code a contract depends on. |
| `inconclusive` | The analysis could not decide, execution hit a bound or the failure had no replayed contract clause. |

Expected faults must be rejected. An equivalent control needs a nonempty
reason and must prove equivalent. Controls earn no fault coverage.
`--strict-coverage` also requires a rejected fault for every concrete proof
root, including `main`. Check `faults.uncovered` even in the default mode.
Any unmet expectation makes the report incomplete. Exit 2 covers malformed
manifests, nonunique matches, unproved baselines, timeouts and stale evidence.
A deadline or solver limit cannot count as a rejection.

- Use 1 to 32 uniquely named trials in at most 256 KiB. Start each name
  with a lowercase ASCII letter and use up to 63 further lowercase letters,
  digits or underscores. Each replacement fragment and reason is bounded
  to 8 KiB of UTF-8. Each `before` must occur exactly once in the baseline.
- The baseline must prove in the acyclic scalar calls profile. Targets
  must be pure scalar functions or instantiated templates with explicit
  IDs. Protected contract helpers remain uncovered.
  The checked edit must preserve the interface, calls and other graph
  nodes. Checked operations may add failure edges to the target's scalar
  cleanup plan. Both plans must have no owned slots or finalizers.
- The summary schema is `semaprax.contract-fault-summary.v1`. Replay
  requires the full `semaprax.contract-fault-report.v1` and the same
  inputs, manifest bytes, tools and options. The result covers the
  declared trials. It cannot establish that the requirements are complete.

See the [focused regression](test_contract_faults.py) for a locked
provider, a weak guarantee and the rejected edits.

### Choose a body by stable ID

When two functions have identical bodies, select the target by its
declaration ID. Get the source digest from the compiler. For a project,
pass the same `semaprax.toml` to both commands. The digest and byte ranges
refer to the checked entry projection, which can include provider bodies.

```sh
semaprax verify --fault-targets pick.spx > "$TMPDIR/targets.json"
jq '{schema:"semaprax.contract-faults.v1",source:.source,
     faults:[{name:"zero",target:"faults.pick",body:"{ 0 }"}]}' \
   "$TMPDIR/targets.json" > "$TMPDIR/body.json"
semaprax verify --contracts pick.spx --solver "$PYTHON" --scratch "$TMPDIR" \
    --faults "$TMPDIR/body.json" --full
```

The `body` field includes both braces. Only the compiler supplies offsets.
The verifier independently gets the ranges on a private copy, checks the
source digest and graph revision and compares the complete candidate
graph. Even a whitespace change in a standalone file invalidates the
selector. The `before` and `after` form remains available for unique
fragments. Use exactly one form per trial.

For the [two identical bodies](test_fault_targets.py) the compact UTF-8
manifest targeting `faults.second` used 196 bytes including the digest.
Matching from `fn second` through the closing brace in both `before` and
`after` took 233 bytes. Selecting both declarations took 256 versus 411
bytes. These counts use names `bad_second` and `bad_first`, replacement
`{ 0 }`, no JSON spaces or trailing newline, and exclude discovery,
command and response bytes. They measure manifest size only.

### Challenge a generic implementation

Use the template's stable declaration ID in either manifest form. Each
[generic trial](test_generic_faults.py) checks exactly the concrete
`i64` and `bool` substitutions retained by the compiler. The candidate must
preserve the complete instance inventory, type arguments, ordered contracts,
effects, call edges and ownership constraints. The verifier checks each
revision's instance references and binds both full graphs. A helper used
by a contract stays protected even through a generic call.

Each `trials[].instances` row records the execution ID, ordered type
arguments and verdict. For example, take a function that promises to
return the first of three values. A replacement returning the second
only when all three differ violates the promise for integers. Three
distinct booleans are impossible. The integer instance is `rejected`
and the Boolean one is `equivalent`. This yields `mixed` and exit 4.
Only the integer instance earned coverage. A candidate satisfying a
weaker contract can instead produce a `survived` row with the distinct
returns replayed through typed wrappers. A caller failure alone earns
no credit for an instance. A passing run establishes no result for
uninstantiated types.

### Check proofs against the interpreter

A static proof depends on the translation of the program to solver terms.
Use `--exercise` to compare predicted values with actual execution. For example,
save this module as `narrow.spx`. The only valid argument to `narrow` is
unlikely to appear in an ordinary boundary sample.

```semaprax
module exercise;
@id("exercise.narrow") fn narrow(x: i64) -> i64
    requires x == 123456789
    ensures result == x
{ x }
@id("exercise.main") fn main() -> i64
    ensures result == 123456789
{ narrow(123456789) }
```

```sh
set -- verify --contracts narrow.spx --solver "$PYTHON" --scratch "$TMPDIR" --exercise --strict-coverage
semaprax "$@" --full > "$TMPDIR/exercise.json"
semaprax "$@" --replay "$TMPDIR/exercise.json"
semaprax interpret narrow.spx --function exercise.narrow --arg 123456789
```

The [selector](exercise_inputs.py) checks zero, one, minus one, both signed
limits, both booleans and combinations of arguments against the actual
preconditions. It reuses the solver's satisfying domain witness when needed.
The case above has origin `solver`. The [runtime check](contract_exercise.py)
substitutes concrete inputs in the lowered body and compares the expected
scalar with the bound interpreter outcome, even if a different value would
also satisfy the postcondition. It never executes a refuted or unproved
function as an exercise root.

With a seed, the compiler uses the [property generator](../../src/properties/sampler.rs)
to fill a private 256 KiB table. Policy `property-splitmix64-v1` uses each
function's first available execution slot as its stream index. There are
32 candidate rows with eight 64-bit draws per row. The first two ordinary
proposals keep priority, then seeded and ordinary proposals alternate.
Scalar proposals mix signed words, small positive recursion ranks and,
for acyclic calls, values near the domain witness. Boolean values use the
low bit. Record fields and variant tags and payloads follow declaration
order, cycling through the eight columns for wider variant layouts.

The selectors discard duplicates and check preconditions before execution.
The regular domain witness remains available if sampling misses a narrow
domain. A small budget or restrictive precondition can leave no accepted
`seeded` case. Inspect each case's `origin` in the full receipt. The
`exercise.seed`, `exercise.sampling` and `exercise.draws` fields bind the
canonical decimal seed, policy and SHA-256 digest of the table. Passing
samples give evidence for those executions alone.

For a pure acyclic scalar module, the `calls` engine supports direct calls
and concrete `i64`, `i32`, `u8`, `usize` and `bool` substitutions. The
[width regression](test_integer_width_contracts.py) checks signed 32-bit,
unsigned 8-bit and unsigned 64-bit index arithmetic. Conversions between
`i64` and `usize` or `u8` check representability. Widening from `i32` to
`i64` preserves the sign. This extended profile excludes recursion, variants,
inline expansion and uniqueness analysis. For a
generic instance it adds one private forwarding function, checks that
the original graph nodes match and checks the concrete call target and
argument order. The full report includes its `wrapper_suffix`. For a locked
scalar project the same checks run on the verified entry projection.
The `--list-laws` option excludes `--exercise`.

- `--exercise-limit N` permits 1 to 128 interpreter executions in total.
  The default is 32. Each concrete function gets at most 16 cases. Unused
  slots remain available to later functions.
- Use `--exercise-seed 7` to look for faults between boundaries. Repeat the
  same seed, limit and proof options on replay. Omit the seed to keep the
  ordinary boundary and solver selection.
- Read `analysis.status` for the static verdict in the full receipt. The
  separate `exercise` section names every concrete function, its coverage
  and reasons for any skips, including empty domains and unsupported profiles.
  The summary schema is `semaprax.contract-exercise-summary.v1` and the
  receipt schema is `semaprax.contract-exercise.v1`.
- By default a partial sample preserves the static verdict. With
  `--strict-coverage`, any missed function or interrupted case makes an
  otherwise successful run incomplete (exit 4). Passing samples add no
  proof credit. Fuel and depth limits stay distinct from contradictions.
- A disagreement always exits 3. Both projections include the first
  `exercise.contradiction`, with the selector, ordered arguments, predicted
  value, actual outcome and interpreter digest. Reports can disclose input
  and output values. Repeat the same options on replay. The full receipt
  binds the compiler, tools, source, graph, proof and executions together.

For recursive functions the exercise checker executes the checked graph
with concrete inputs to predict each result. A recursive summary can allow
several results and cannot supply that prediction. The sign and field
boundaries, satisfiable domain and guarded recursive edges guide selection.
Unadmitted inputs do not reach the interpreter. An input outside the
model's evaluation bound may be skipped during selection. If no model
case can run, inspect `depth_limit`, `fuel_limit`, `empty_domain`,
`solver_unknown` or the unsupported profile reason. A timed-out case
marks coverage partial. The outer CLI deadline can still refuse the command.

Run these examples from the repository root with the same trusted tools.

```sh
dir=scripts/graph_review
set -- verify --contracts "$dir/record-mutual.spx" --solver "$PYTHON" --scratch "$TMPDIR" \
  --record-rank walk.left walk.remaining --record-rank walk.right walk.remaining \
  --exercise --exercise-limit 6 --strict-coverage
semaprax "$@" --full > "$TMPDIR/walk.json"
semaprax "$@" --replay "$TMPDIR/walk.json"
semaprax verify --contracts "$dir/variant-induction.spx" --solver "$PYTHON" \
  --scratch "$TMPDIR" --variant-induction --exercise --strict-coverage
```

The last example should exit 4. The proof covers the countdown at 64,
but the exercise model allows eight active calls per variant function.
The [focused regression](test_recursive_exercise.py) also checks a
three-step call, which fits. The explicit `--variant-induction` option
selects guarded induction on standalone Copy variants. Omit it for
the ordinary bounded variant call profile.

Each flat record case lists field IDs and values in declaration order.
Acyclic records admit `i64`, `bool`, `string` and their individual `Option`
forms. The checked helper passes the record once, by ownership when it
contains text. It checks each constructor, payload ID and decoded literal.
A record with `None` and one with `Some("")` get different cases. For
example, `{"case":"core.option.some","value":{"text":"é🙂"}}` carries
six UTF-8 bytes. The [exercise tests](test_record_exercise.py) also cover
an embedded NUL, quote and backslash.

Text witnesses allow 256 bytes per field and the complete generated
record literal allows 4096 bytes. A domain requiring longer text yields
`unsupported_text_bound` even if static analysis proved the function.
Recursive record exercises keep the existing integer and boolean profile.
Unary scalar helpers in a record module use the record prover's own model
and execute directly with the original function ID.

For a [tuple result](../../docs/TUPLES-V1.md#prove-the-order-of-a-result),
`tuple_result` records the type and ordered field identities in the proof.
Each exercise case has an `expected.tuple` type ID and `expected.fields`
in declaration order. The helper calls the function once and compares
the projections to their predicted values. Read `exact_tuple_match` for
the outcome. The [regression](test_tuple_contracts.py) swaps two integers
and reverses two failing operations to check first-fault selection.

Each structured variant argument names its type, active case and field IDs.
For a variant result the checked helper matches the predicted case and
compares every active payload value. Its scalar result is 1 on an exact
match and 0 otherwise. Read `exact_variant_match` for the decision.
The per-case `wrapper_suffix` and digest bind the helper to the input.

For a returned-value disagreement in these profiles, `contradiction`
retains the original observation. Its `reduction` tries smaller admitted
numbers, shorter text and false in place of true, keeping variant tags fixed.
The same per-function and total execution limits apply. Read `reduced` for the
smallest disagreement found in that pass. This bounded search gives no
global minimality guarantee.

To run a supported case automatically on the interpreter, native and Core Wasm
targets, use [the local comparison tool](../verification_audit/BACKENDS.md#replay-a-proved-input-on-all-three-targets).
It replays the full standalone receipt before selecting the case.

To check the same witnesses manually on another backend, use the full row's
`parameters`, `return_type` and each case's `args`. Use a private copy
of the verified source and append the exact forwarding suffix for an instance.
For an admitted [Web export](../../docs/WASM-SCALAR-EXPORTS-V1.md),
build with `semaprax build narrow.spx --target web --export exercise.narrow -o web-out`.
Call the generated `runtime.functions["exercise.narrow"](123456789n)`.
Convert signed decimal inputs to JavaScript `BigInt` and boolean strings by
comparison with `"true"`. Compare the typed result or normalized failure.
For native execution, use a separate checked harness whose `main` calls the
same function with the case literals and returns its signed result, mapping
booleans to 1 and 0. Check the harness call target and unchanged dependencies,
build with `semaprax build harness.spx --target native -o probe` and read
the full printed value. Bound external runs with a deadline. Record crashes,
traps and tool errors separately. Neither target runs as part of this option.

See the [focused controls](test_contract_exercise.py) for exact replay,
narrow and empty domains, coverage limits and an injected discrepancy.

An exercise samples the functions of one module. To find integer, floating-point, text or collection
operations whose encoding has no concrete test, use the
[operation coverage check](OPERATION_COVERAGE.md).

### Verify a locked dependency

To check a consumer and its actual provider bodies, run these commands
from the project root. Use the same trusted solver and private scratch
directory as above. Inspect the [dependency subjects](../../docs/PROJECT-DEPENDENCIES-V1.md)
and existing lock first. Create the [project lock](../../docs/PROJECT-LOCK-V1.md)
with `semaprax lock . --write` only when accepting the selected versions
and implementations.

```sh
set -- verify --contracts semaprax.toml --solver "$PYTHON" --scratch "$TMPDIR"
semaprax "$@" --full > "$TMPDIR/entry.json"
semaprax "$@" --replay "$TMPDIR/entry.json" --explain
```

The `project.scope` value `scalar_entry` covers the functions retained by
the scalar entry linker. Check `project.declarations` for their persistent
IDs, source paths, module names and local spellings. Two modules can both
define `value`. Their callers still refer to distinct IDs. Disconnected
exports, test modules and provider entry points outside that list have no
proof here. Every retained function needs an explicit ID and a postcondition.
The route excludes authored aggregate types, host imports, effects and
joined program locks. The scalar solver limits still apply.

For a generic helper, read `project.instances` and match each `template`
to its declaration ID. The declaration path identifies the exact
`project.subjects[].source` for an external package, including its name,
version and subject digest. Each instance records its ordered `type_arguments`,
the compiler's `instance` key and the execution `id` used in proof results.
Only concrete `i64`, `i32`, `u8`, `usize` and `bool` substitutions in the checked entry are
eligible. The compiler refuses an unsupported substitution even alongside
a supported one. The verifier compares the solver's complete set of
functions, templates and instances with the linked entry before reporting
success. A template's summary covers those instances alone. It establishes
no theorem for arbitrary types. Unused templates are outside this scope.
To prove a selected provider template without a concrete caller, use
[the equality-partition checker](TEMPLATES.md#prove-an-unused-template-in-a-locked-package)
with the same manifest, package name and declaration ID.

For example, the [generic regression](../test-locked-contracts.py) calls
`choose<i64>(41, 7)` and `choose<bool>(true, false)`. The helper promises
to return its first argument. Replacing the body with the second argument
produces a separate failing input for each type. The verifier replays each
through a checked interpreter wrapper with explicit type arguments.

The compiler verifies the lock, checks the scalar interface and joins the
held sources into a private module. It compares the checked graphs before
running the solver. It allows display names and declaration order to change
and accounts for the standalone compiler's built-in Option and Result
declarations. Calls, contracts, operands and cleanup order must agree.
The verifier checks the actual callee body and replays supported failures
through the interpreter on that same linked module.

Full reports use `semaprax.project-contract-verification.v1` and summaries
use `semaprax.project-contract-summary.v1`. Both bind the project revision,
lock digest, manifest, interface, workspace graph, dependency inputs and
exact private source. A stale lock or receipt fails with exit 2. The compiler
rechecks held inputs before releasing the result. Keep the workspace
quiescent while running the command. These checks detect observed drift
and grant no write or execution authority.

`semaprax verify --contract-source semaprax.toml` emits an authenticated
`semaprax.contract-source.v1` projection with `schema`, `authority` set to
`none`, `project` and `source`. It establishes no proof. Its source and project
binding are disclosed on stdout, so use a trusted workspace and handle the
output accordingly. The projection grants no ambient network authority.
For a full exercise receipt, the [backend replay](../verification_audit/BACKENDS.md#replay-a-proved-input-on-all-three-targets)
accepts an absolute manifest path as `--source` and a concrete execution ID
from `project.instances` or an ordinary function ID. It replays the exact
receipt before case selection and checks projection and project binding
before and after execution.

The [focused regression](../test-locked-contracts.py) builds a local
provider and consumer. Run it with absolute `SPX`, `PY` and `TMPDIR` paths.

### Find the failing input

Add `--explain` to the summary command, including during replay. It keeps
the same receipt digest and adds up to eight interpreter-confirmed failures.
Read `failures_omitted` for the count beyond eight. A failure includes its
function, phase, clause when applicable, status and any reported index.
The [square example](../../benchmarks/cross-language-v1/ailang/square.md)
shows an arithmetic failure in the body at `Input { count: 3037000500 }`.

Treat both `--explain` and `--full` as sensitive. The default summary omits
arguments. The explanatory view omits an entire argument group if any one
value exceeds 256 UTF-8 bytes or the group exceeds 2048 bytes. It marks
that omission with `argument_omitted` or `arguments_omitted`. Structured
values count as encoded JSON. An empty failure list alone proves nothing.
Use the verdict and scope. Choose only one of `--explain` and `--full`.

### Verify independent files together

```sh
semaprax verify --contracts --batch a.spx b.spx --full \
  --solver "$PYTHON" --scratch "$SCRATCH" --timeout-ms 300000 > batch.json
```

Pass 2 to 64 standalone files in order before the flags. Each file has its
own graph, assumptions, solver queries and checked counterexample replay.
Two files can declare the same stable ID. A path repeated through a hard link
or symbolic link is refused. Use separate invocations for Projects, sessions,
other projections, specialized proof modes or runtime exercises.

The dedicated worker verifies one module at a time. Each gets a fresh Z3
context so earlier queries cannot influence model selection. The first
inventory loads the pinned Z3Py 5.5.0.0 wheel. Between modules the worker
temporarily replaces its private default-context reference and restores it
even on error. This relies on a single proof thread and the pinned binding.
It never resets native solver memory. A deadline can still interrupt a proof.

The worker shares initialization and pinned tool reads. It checks the input
inventory before analysis, compares each receipt with its pinned source and
tools, then checks the inventory and tool identities again before returning.
Keep the inputs unchanged for the whole call. This detects drift at the
checks and does not lock the files. Each input is limited to 1 MiB and the
total to 8 MiB. The complete result must fit in 4 MiB. One wall deadline
covers the worker, 120 seconds by default and at most 300 seconds.

`semaprax.contract-batch.v1` contains an ordered `modules` array. Each entry
pairs the SHA-256 digest of the absolute UTF-8 path with its full
`semaprax.contract-verification.v1` receipt. The batch has no authority and
proves no runtime resource limits. Exit 3 means at least one refutation,
4 means at least one incomplete result with no refutation, and 0 means all
files were proved within their reported scopes. Check individual receipts
even on exit 3. Refusal, deadline or detected drift gives exit 2 without a
partial report.

Repeat the command with `--replay batch.json` and omit output redirection.
Replay recomputes every proof and requires byte equality. Moving or
reordering files invalidates the batch even when their contents match.

### Recheck edits to one file

For an editor, start one process with `--session --full` and keep its pipes
open. Use an existing source file, an absolute trusted Python executable
with the pinned solver, and a private scratch directory as above.

```sh
semaprax verify --contracts path/to/module.spx --solver "$PYTHON" \
  --scratch "$TMPDIR" --full --session --timeout-ms 30000
```

1. Save a complete edit at that same path. Hash its exact bytes with
   SHA-256. Send `sha256:`, 64 lowercase hexadecimal digits and one LF
   to standard input. Flush the pipe.
2. Read one line up to 4 MiB including the LF. Keep the file and tool
   installation stable until the response arrives. Match its `source`
   against the submitted digest. Check `status` and the covered functions.
   A refutation or an incomplete check leaves the session open.
3. Repeat with the next edit, up to 32 requests. Close stdin and wait
   for exit 0. Start a new process for more edits.

Each line is the ordinary standalone full receipt. Keep it private.
Use the normal `--replay` command with the matching source to replay a
saved line. The [editor example and regressions](test_compiler_session.py)
show the byte protocol. A request cannot select a new path or modify a file.
Sessions accept standalone modules only. Use separate invocations for
manifests, replay, rank options, list laws, variant induction, exercises,
fault trials and other projections.

Every request compiles the source again and checks the tools and source for
drift. The worker keeps the Python and Z3 installation loaded. It shares the
bounded compiler identity check below across edits. It never uses an earlier
verdict to answer a request. Each request gets a fresh deadline. The same
timeout applies separately to waiting for the next input line and shutting
down. Keep reading the output while the child runs.

An invalid, oversized, truncated or stale request, a compiler refusal, a
worker failure or a timeout ends the session with exit 2. Treat a missing or
partial response as a failed check. Restart after correcting the input.
Completed responses stream before the final scratch cleanup. Check the
exit status for shutdown and cleanup errors.

### Limit the verifier process

The default process deadline is two minutes. Use `--timeout-ms 5000`
for five seconds. The accepted range is 1 through 300000 milliseconds.
In standalone mode the compiler drains at most 4 MiB of standard output and 64 KiB of standard
error plus a byte to detect excess on each pipe. A deadline or output limit
violation exits 2 with no verdict. On Unix the compiler terminates its own
verifier process group on these failures. Other hosts terminate the direct
child only. A trusted solver must keep descendants in the group and remove
its own temporary files. The compiler removes its staged files and
refuses to publish a verdict if unexpected files prevent scratch cleanup.

The embedded modules are staged as a single `verifier.bundle`, not as loose
Python files. The [loader](bundle_loader.py) checks its SHA-256 against the
digest supplied by the compiler and imports only those bytes from memory.
Every tool inventory rereads the whole archive and compares its bytes with
the authenticated copy. Receipts still list each module's own digest. An
archive over 8 MiB is refused.

For independent-file batches the first inventory copies up to 48 MiB of
the loaded solver library into a temporary file in private scratch space
while hashing it. Budget this disk space in addition to the compiler copy.
Each later inventory validates the loaded path and compares a newly opened
stream against the saved bytes in blocks of at most 512 KiB. Short reads,
unequal bytes or extra bytes on either side stop the check. Larger
libraries use streaming SHA-256 every time. Neither the file
metadata nor a previous proof can satisfy a later check.

For executables up to 320 MiB, a background reader snapshots the compiler
while the verifier loads its tools. A standalone check holds the bytes in
memory. A session keeps a temporary file in the worker's private scratch
directory. On macOS the launcher first asks the filesystem for a copy,
which can share blocks on APFS. The worker opens it and unlinks it.
Elsewhere the worker writes the temporary file. Allow up to one executable's worth of additional
disk space. Only the worker holds that handle. The snapshot is never executed.
Each live check, including the first, compares the reopened executable byte
for byte through EOF. Read or write failures stop the check. Larger binaries
use streaming SHA-256 on every read. No verdict survives the invocation.

The compiler creates the graph while the main thread loads Z3 and inventories
the tools. The live compiler check still runs immediately before each graph,
and analysis starts only after both threads finish and the tools match the
session. The final live compiler read also overlaps the second inventory.
If a complete, well-formed first request is already waiting, that proof's own
checks pin the tools. A partial request does not defer the initial pin.
Otherwise the worker pins them before it waits for a request. The bounded
child deadline kills and reaps the direct child; it is not a process-tree
supervisor for programs that spawn descendants.
On macOS the worker hashes the staged copy in blocks up to 2 MiB,
requiring its full expected length and immediate EOF.

See the [first proof scheduling](../../benchmarks/cross-language-v1/ailang/contract-first-proof.md),
the [overlapping checks](../../benchmarks/cross-language-v1/ailang/contract-overlap.md)
and [earlier startup measurements](../../benchmarks/cross-language-v1/ailang/contract-startup.md)
for the memory and latency tradeoff and an optional setup step for a trusted
solver environment.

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

## Prove contracts over record fields

For a module whose contracted functions each take a single flat record,
`i64` or `bool`, add `--record-contracts`. Use the same trusted tools and scratch directory
as above. Both examples contain a deliberate failure and exit 3. Run each
command separately.

```sh
DIR=benchmarks/cross-language-v1/ailang
set -- --compiler "$SPX" --scratch "$TMPDIR" --record-contracts
"$PYTHON" -IB scripts/graph_review/verify_contracts.py "$@" --source "$DIR/record_fields.spx"
"$PYTHON" -IB scripts/graph_review/verify_contracts.py "$@" --source "$DIR/permissions.spx" --verdict
```

The [record checker](record_contracts.py) checks each authored function with
contracts and lists uncontracted functions, including an uncontracted
`main`, in `scope.excluded`. It accepts compiler module graphs v10, v21 and v22
and quantified v15 modules with no permits. The literal suffix profile
also accepts a v77 graph with the checked helper described below. Character
access uses a v69 graph. The checker requires persistent explicit function and record IDs,
one to eight fields of type `bool`, `i64` or `string` (optionally wrapped in
`Option`), a scalar `bool` or `i64` result or an
[`Option` or string result](#prove-an-option-or-string-result), and at least one
postcondition per selected function. Acyclic functions may also return a canonical
two- through four-field tuple of `bool`, `i64`, `i32`, `u8`, `usize`, `char`, `f32` and `f64` when their single
argument is an admitted scalar or such a tuple. Tuple `char` fields are modeled
as Unicode scalar integers from U+0000 through U+10FFFF, excluding surrogates;
their equality and ordering use scalar values. This character model is not
combined with byte-level text operations. Concrete tuple witnesses use canonical
`\u{...}` character literals and independently checked field identities. Tuple `i32`, `u8` and 64-bit `usize` values retain their exact machine bounds, and checked
addition, subtraction and multiplication select the original arithmetic fault.
Tuple uniqueness with these additional types and conversions between types
remain unsupported and give no proof. See [float tuple fields](#float-tuple-fields)
for IEEE semantics and limits. Use immutable locals, field reads, direct record
bindings, exhaustive unguarded option cases, conditionals, logical operators
and scalar comparisons. Arithmetic supports signed `+`, `-` and `*`.
Use `string_len`, `string_starts_with(text, literal)`, and equality or
inequality against literal text. Acyclic roots can also use [literal searches](#literal-text-searches).
Direct calls to contracted unary functions
are supported in bodies. The checker expands those calls in evaluation order.
It admits scalar-field record constructors. Direct recursion and explicitly ranked
groups of Copy record functions use the induction profiles below. Other recursive calls, user calls
inside clauses and helpers lacking a postcondition are refused.
Unrecognized shapes, extra proof options and unsupported calls fail closed.

### Float tuple fields

Tuple `f32` and `f64` fields are IEEE-754 values, never real numbers. An input
ranges over every bit pattern. The model covers literals, negation, `+`, `-`,
`*`, `/` rounded to nearest even, and all six comparisons. `+0.0 == -0.0` holds
and NaN differs from itself, so `ensures result.0 == t.0` is refuted by NaN
unless a precondition excludes it. Proof rows carry `float_model`.

Receipts store a float as tagged bits, for example `f64:8000000000000000`
for negative zero, or as `f64:nan`. The language leaves NaN sign and payload
unspecified, so NaN is one class and a payload in a receipt is refused. The
exercise helper tests the sign of a zero through its reciprocal and tests NaN by
self-inequality. Other values use `==`, which is exact for them. The
[backend audit](../verification_audit/exercise_tuple_check.py) decodes the bits
and checks these comparisons with separate code.

These cases remain incomplete: a scalar `f32` or `f64` parameter with a tuple
result, a scalar float result, calls such as `f64_abs`, conversions, and float
fields in ordinary records. A float tuple with a `bool` or `i64` result can be
proved, but its exercise reports `unsupported_float_scalar_result`. Float
queries use `float_rlimit`. Arithmetic that exceeds it or the one-second solver
timeout reports `solver_unknown`. Reduction leaves float fields unchanged.

The [float regression](test_tuple_float_contracts.py) covers both zeros, NaN,
a wrong order, a lost zero sign and forged receipts.

### Prove an Option or string result

An acyclic function of one flat record may return `Option<i64>`,
`Option<bool>`, `string` or `Option<string>`. The body can project a field
or construct the result in a conditional or an `Option` match. State what the
caller may observe with `match result` for a Copy payload and
`match borrow result` for text.

```semaprax
@id("m.label") fn label(f: Flag) -> Option<string>
    ensures match borrow result { Some(t) => f.flag && t == "é", None => !f.flag, }
{ if f.flag { Some("é") } else { None } }
```

The proof tracks the tag apart from the payload, so `None` and `Some("")`
differ. Text results always use the `utf8_bytes` model. A matching length or
prefix does not establish equality, and `"zz"` cannot stand in for `"é"`.
`owned_result` records the result type, whether it has a tag and its payload
type. A proof covers the written postconditions only.

With `--exercise`, a checked helper calls the original function once and
compares the returned tag and bytes. `expected` holds
`{"case":"core.option.none"}`, `{"case":"core.option.some","value":...}` or
`{"text":...}`. Read `exact_result_match` for the outcome. On a difference,
`result_mismatch` is `tag` or `payload`.

An encountered result exceeding 256 bytes makes the exercise incomplete with
`unsupported_result_text`, even if shorter cases were selected. Recursive functions,
scalar parameters, `Result`, other payload types, direct comparison
of two `Option` values, uniqueness and the separate native and Wasm exercise
audit are unsupported for these results. See the
[focused regression](test_record_results.py).

### Prove a recursive countdown on a record

In [record-countdown.spx](record-countdown.spx), each call decrements
`count` and passes along `enabled`. The contract requires a nonnegative
count and promises that the answer is the original flag. To check the
whole signed input domain allowed by that precondition, run the following
from the repository root with the [solver setup](#use-the-compiler-command).

```sh
semaprax verify --contracts scripts/graph_review/record-countdown.spx --solver "$PYTHON" --scratch "$TMPDIR" --full
```

Read `analysis.functions[0].induction`. The checker selects the first
`i64` field in declaration order and identifies it by field ID. In this
example `countdown.count` decreases along one recursive edge. The same
check is available through the Python `--record-contracts` command.
An uncontracted `main` remains outside the proof.

The input must be a flat record passed by value with only `bool` and
`i64` fields. The body may contain up to eight direct calls to itself.
No other calls are allowed in this recursive function or its clauses.
The checker first proves that the preconditions are safe in order and
admit at least one input. Every admitted input must have a nonnegative
rank. At each call the checker covers evaluated arguments, callee
preconditions and strict descent on the selected path. Only then can it
use the postconditions of that smaller call for a fresh result. Finally
it proves the caller's own postconditions, including checked arithmetic.

A failed induction step can reflect a weak contract. The checker expands
the concrete input separately and requires an exact interpreter status
and contract trace before reporting a refutation. Replay uses at most
12 active frames within the record expression and event budgets. A
nondecreasing rank, unresolved solver query or exceeded replay bound
leaves the check incomplete. The induction proof has no unrolling bound
on `count`. It makes no promise about the runtime stack, fuel or elapsed
time. See the [regression cases](test_record_induction.py).

### Choose rank fields for a recursive group

In [record-mutual.spx](record-mutual.spx), `left` and `right` alternate
as the input position increases. Both decrease the remaining length.
Supply the stable IDs of the functions and their rank fields.

```sh
semaprax verify --contracts scripts/graph_review/record-mutual.spx \
  --solver "$PYTHON" --scratch "$TMPDIR" --full \
  --record-rank walk.left walk.remaining \
  --record-rank walk.right walk.remaining
```

Choose one through eight distinct, explicitly identified `i64` fields per
function. The order for each function is significant. The first differing
component must decrease, so a later counter may reset. Every component
must remain nonnegative. The Python command takes the same selections
with `--record-contracts`. Repeat them on replay.

Each selected function follows the flat record rules above, with up to
eight body call sites inside its group. All members must reach one
another and select the same number of fields. The checker uses each
callee's own preconditions and postconditions with its actual argument.
It checks each edge under the path condition, including lazy operands.
In a full report, `induction.fields` names the caller's fields and
`checked_edges` identifies sites, targets and target fields. If a member
fails, a successful local proof becomes incomplete and `blocked_by`
identifies the failing members. The [group regression](test_record_mutual.py)
also checks two-component descent and a wrong flag through the interpreter.
Runtime limits remain outside the proof.

#### Compare the countdown with AILANG

We ran the same flag-preservation contract in [countdown.ail](../../benchmarks/cross-language-v1/ailang/countdown.ail)
and [record-countdown.spx](record-countdown.spx) locally on macOS arm64.
The comparison covers `down` only. It uses AILANG 1.10.0 with Z3 4.12.5
and the SEMAPRAX debug compiler with z3-solver 5.5.0.0. The solvers
and proof methods differ. These results concern this contract only.

| Input or edit | AILANG with checked integer model | SEMAPRAX |
| --- | --- | --- |
| All nonnegative signed counts | Inconclusive at depths 2 and 6 | Proved by induction on `count` |
| Count from 0 to 3 | Verified at depth 6 | Proved |
| Negate the flag at zero | Replayed failure at 0, true | Replayed failure at 0, true |
| Negate the flag passed to the next call | Replayed failure at 1, false | Replayed failure at 1, true |

Run the following command from the AILANG fixture directory and the
SEMAPRAX command above from the repository root. Add `--explain` in
place of `--full` for the compact SEMAPRAX failure report.

```sh
ailang verify --json --strict --int-model=int64 countdown.ail
```

For the deeper check, add `@verify(depth: 6)` immediately above
`export pure func` in a private copy. AILANG reported
`bounded_unrolling_inconclusive` at both depths. For the bounded control,
keep depth 6 and add `&& d.count <= 3` to each precondition. For each
negative control, start with the original files and negate only the
indicated use of `d.enabled`. Both runtimes confirmed the two defects.
See [AILANG's verification guide](https://ailang.sunholo.com/docs/guides/contracts)
for the scope of bounded recursion checks.

### Prove a finite range over symbolic inputs

The same command checks bounded signed ranges in preconditions and
postconditions. For example, the following condition covers every admitted
64-bit input. Only the range index is enumerated.

```semaprax
module m;
@id("m.pick") fn pick(x: i64) -> i64
    requires forall i in 0..3: x >= i
    ensures forall i in 0..=2: result >= i
    ensures exists i in 1..4: i < result
{ x }
@id("m.main") fn main() -> i64 { pick(2) }
```

Changing `0..=2` to `0..=3` gives a counterexample with argument `2`.
The interpreter trace confirms three successful checks before the failed
check at index `3`. A direct `forall` clause or conjunct reports this index in
`witness.replay.index`. A Boolean quantifier inside another expression can
instead contribute to a failure of the enclosing clause.

The checker validates the generated loop and predicate, records both in
`expanded`, and follows short-circuit evaluation. Empty ranges give true
for `forall` and false for `exists`. Each range allows up to 32 iterations
and scalar captures within the existing expression and trace budgets.
Dynamic signed endpoints are also accepted when the solver proves that the
range has at most 32 iterations using the input domain, prior preconditions,
the active lazy path and preceding fault exclusions before expansion. Endpoint
arithmetic remains checked. The verifier refuses unproved bounds. For example, an
identity function can use `requires 0 <= x && x <= 32` and
`ensures forall i in 0..x: i < result`.

The scalar profile excludes nested ranges, list iteration and uniqueness
checks on quantified clauses. See the [focused controls](test_range_contracts.py).

### Prove map and filter lengths

Use `--list-laws` on a checked module with concrete `std.list.map<i64>` or
`std.list.filter<i64>` calls, or pass the manifest of a locked joined program.
The [focused test](test_list_laws.py) exercises both forms. To try the
[bundled pipeline](../../benchmarks/cross-language-v1/ailang/pipeline/bundled/src/app.spx)
from the repository root, copy it into a fresh private directory and generate
a lock for that copy. Use the trusted Python interpreter above and absolute paths.

```sh
demo=$(mktemp -d "$TMPDIR/list-laws.XXXXXXXX")
cp -R benchmarks/cross-language-v1/ailang/pipeline/bundled "$demo/app"
"$SPX" lock "$demo/app" --write
set -- verify --contracts "$demo/app/semaprax.toml" --list-laws --solver "$PYTHON" --scratch "$demo"
"$SPX" "$@" --full > "$demo/laws.json"
"$SPX" "$@" --replay "$demo/laws.json"
```

For a manifest the checker requires a current [joined program lock](../../docs/PROJECT-PROGRAM-V1.md#program-instances-v2).
It checks the entry graph against its canonical single-module projection
and matches map and filter instances and callback targets against the
joined entry inventory. Test-only targets stay outside the proof. Source,
lock, dependency and tool changes invalidate the old receipt. To use one
checked source file, pass its path in place of the manifest.

The [loop checker](list_law_shape.py) reads each concrete instance in the
compiler graph. It verifies the allocation from the input length, the input
read at the current position, the callback argument, each append, the
increment and the returned owner. Every call must supply a direct reference
to a pure, supported scalar body. The report binds each callback and loop
to their graph digests and lists the source call sites.

For every admitted scalar vector length `n` from zero through 16,777,216,
[the induction](list_law_induction.py) tracks the current position `i` and
the number of elements written. At entry both are zero. After processing
`i` elements, map has written exactly `i` and filter has written at most
`i`. Each iteration starts with `i < n`, so the read and an append fit,
and `n - i` decreases. At exit `i == n`. The argument covers either
filter decision on each iteration, including repeated values.

The summary schema is `semaprax.list-law-summary.v1`. The full receipt uses
`semaprax.list-law-verification.v1`. Proof covers the reported laws on normal
callback returns and assumes allocation succeeds. The callback safety check
uses the entire signed input domain independently of any one caller. A
callback that can overflow appears in `scope.callbacks_with_faults` with
a singleton interpreter replay in the full row. A wrong append count needs
a concrete interpreter witness before the checker reports a refutation.
A skipped map append violates length. A second filter append can instead
exhaust capacity. Unrecognized loops, computed callback bindings and solver
uncertainty yield incomplete results. Other functions, unrelated contracts,
available memory and execution fuel are outside the claim.

For the position of every element after `values.reverse()`, use the separate
[vector reversal checker](VECTOR-REVERSE-LAW.md). For the position returned by a
predicate search, use the [first-match checker](FIRST-MATCH-LAW.md).

### Verify map lookups and updates

The [grouped lookup example](map-counts.spx) counts two observations. If
their keys are equal, inserting the second observation must increase the
count without increasing the number of keys. Run the compiler on this
example and save a full receipt in a fresh file.

```sh
set -- verify --contracts scripts/graph_review/map-counts.spx --solver "$PYTHON" --scratch "$TMPDIR"
semaprax "$@" --full > "$TMPDIR/counts.json"
semaprax "$@" --replay "$TMPDIR/counts.json"
```

The [map checker](map_contracts.py) proves each permitted size of the
borrowed map separately. Its first precondition must be `m.len() <= N`
for a literal from zero through four. Keys range over every signed 64-bit
integer in strictly increasing order. Values can repeat. The remaining
arguments range over signed 64-bit integers. Functions must be pure, have
explicit identities and postconditions, and return i64, usize or bool.

Local maps have a known capacity up to 65,536 and at most 64 modeled
insertions per map. Membership, length and fallback lookup use only live
entries. The fallback expression is evaluated even on a hit. Replacement
keeps the existing key. For indexed reads over at most eight insertion
slots, the key's index equals the number of smaller live keys. The checker
requires the index to be in range on every path reaching that read.
A possible bounds, capacity or arithmetic failure gives an incomplete
result. So do unsupported operations, an empty input domain and solver
uncertainty. The proof assumes successful allocation.

To see a counterexample, change `m.insert(b, n + 1)` to `m.insert(b, 1)`
on a copy and run the first command on the copy with `--explain`. The two
input keys and the lookup key must agree. Before reporting a refutation,
the [replay check](map_replay.py) compares the original function graphs,
checks each constructed key, value and argument, then requires the exact
ordered interpreter trace ending at the failed postcondition. The full
receipt binds the source, compiler, verifier and witness.

### Verify UTF-8 map keys

Run the same command with [map-text.spx](map-text.spx). Its borrowed
`Map<string, i64>` starts with `requires map_len(counts) <= 2`. The same
zero through four limit applies. A String argument ranges over valid UTF-8.
The solver represents each byte by a distinct ordered character. It treats
the empty string and a zero byte as different keys. It also distinguishes
precomposed text from the same letter followed by a combining mark.

The string-keyed operations use their own compiler identities. Local maps
admit capacities through 1,048,576, with the same limits on insertion
slots and indexed reads as above. The checker models `map_new`, `map_set`,
`map_has`, `map_len`, `map_get_or`, `map_key_at` and `map_value_at`.
A replacement at capacity must preserve the key count. The receipt records
the key order and the 256-byte limit per string in a replayed witness.
That limit never narrows the proof domain. A larger witness leaves the
check incomplete. A target with a String parameter uses the
[internal strings trace](../../docs/INTERPRETER-INTERNAL-STRINGS-V1.md#contract-trace).
The [regression](test_map_text.py) checks altered keys and values.

### Verify list lookup

Run the [lookup example](list-lookup.spx) through the compiler command.
The example wraps the bundled generic `std.list.get_or` body in a contract that
limits its input to eight elements. The library function itself still
accepts longer vectors.

```sh
semaprax verify --contracts scripts/graph_review/list-lookup.spx --solver "$PYTHON" --scratch "$TMPDIR" --full
```

The [checker](list_lookup.py) binds the concrete i64 instance to the checked
template, execution identity, parameter types and source revision. Its
conclusion covers only this instance. A boolean instantiation is outside the
proof profile. The checker expands a direct call with unchanged
arguments and proves the wrapper for each length from zero through its
declared bound. Elements and fallback cover every i64 and the index covers
every usize. The helper has no clauses of its own. This profile admits
comparisons, conditional reads, length and indexing in a pure helper,
one wrapper and a constant checked entry. A larger bound, unsupported
body or solver uncertainty leaves the proof incomplete.

Change the helper's `<` to `<=` in a copy. Reading index zero on an empty
vector now fails in the body before the wrapper's postcondition. Returning the first
element on a nonempty miss instead produces a postcondition failure
when that element differs from the fallback. Both outcomes require interpreter replay. Before accepting
the trace, the [wrapper checker](list_replay.py) compares capacity, each
ordered push, the final vector binding and the scalar arguments with the
witness. The same vector checks apply to sorted-list replay.

### Verify bounded lists

Save the following as `lists.spx` and use the compiler command above with
`--full`. The [list checker](list_contracts.py) checks each length from zero
through six with symbolic elements spanning the full signed 64-bit domain.

```semaprax
module example.lists;
@id("example.sorted")
fn sorted(v: Vec<i64>) -> Vec<i64>
    requires v.len() <= 6usize
    requires forall x in v: x >= 0
    ensures result.len() == v.len()
    ensures forall i in 1..result.len(): result[i - 1] <= result[i]
    ensures forall x in result: x >= 0
{ let mut w = v.clone(); w.sort(); w }
@id("app.main")
fn main() -> i64 ensures result == 0 { 0 }
```

Replace the body with `{ v.clone() }` and use `--explain` to see an input
and the zero-based position of the first inversion. The position refers
to the right element of the pair. A private wrapper borrows the literal,
calls the original function and checks the interpreter's ordered contract
trace, including every successful predicate before the failure. Indexing
past the end and subtracting one from zero give distinct vector and
arithmetic failures. See the [execution and replay tests](test_list_contracts.py).

The first clause must bound the borrowed input length by a literal at
most eight. Use a single pure vector function with explicit identity, a
checked copy or sorted copy, direct comparisons and direct universal
clauses. An optional constant scalar entry must have a checked postcondition.
The checker recognizes the exact generated copy loop and quantifier helpers.
It assumes the built-in signed sort returns an ascending permutation, with a
distinct input position for every output even when values repeat. This leaves
the implementation of the primitive, allocation and resource limits outside
the proof. The full receipt identifies the model and records excluded
lengths. An empty domain, an unsupported profile and solver uncertainty
each return `incomplete` with a separate reason, including `solver_unknown`
when a solver budget is exhausted.

### Verify binary64 contracts

Run the [increment example](../../benchmarks/cross-language-v1/ailang/rounding.spx)
with the trusted solver and private scratch directory above.

```sh
semaprax verify --contracts benchmarks/cross-language-v1/ailang/rounding.spx --solver "$PYTHON" --scratch "$TMPDIR" --explain
```

At 2⁵³ adding one rounds back to the input. The guarantee
`result > x` fails with the argument `4340000000000000`. Change the
guarantee to `result == x` to prove the rounding result under the same
requirement. Use `--full` for the bound source, graph, compiler, solver
and interpreter evidence.

The [float checker](float_contracts.py) admits one pure, explicitly
identified leaf with one to four parameters, up to eight requirements,
one to eight guarantees and an optional constant checked entry. A binary64
function may use `f64` and signed `i64` parameters and return either type
or `bool`. A binary32 function uses `f32` parameters and returns `f32` or
`bool`. Mixing floating widths is incomplete.

[Expressions](float_terms.py) include literals, parameters, the result,
floating arithmetic (`+`, `-`, `*`, `/`), comparisons, boolean combinations
and conditionals without statements. The binary64 checker also models
[exact functions](../../docs/NUMERIC-FUNCTIONS-V1.md#exact-functions-on-f64)
for square root, floor, ceiling, truncation and absolute value. Integers
support literals, comparisons and conversions. General integer arithmetic
stays outside this profile.

The receipt identifies the IEEE 754 width, gradual underflow and rounding
to nearest with ties to even after each arithmetic operation. For example,
`(x + 1.0f32) - x` returns zero at `16777216.0f32`. The domain includes
signed zeros, subnormals, infinities and NaN. Ordered comparisons with NaN
are false. NaN differs from itself. The two zeros compare equal but division
observes their signs. Use `requires x == x` to exclude NaN when proving a
clamp that assumes ordered input.

`f64_from_i64` rounds to the nearest representable value with ties to even.
`i64_from_f64` checks the interval [−2⁶³, 2⁶³) before truncation toward
zero. A round trip of 2⁵³ + 1 loses a unit. The largest signed input rounds
up to 2⁶³ and fails on conversion back. The checker models operand order,
lazy boolean evaluation, selected branches and every preceding clause.
An executed conversion failure can occur in a requirement, the body or a
guarantee. The selected `semaprax.convert.v1` code is 1 for range and 2 for
NaN. A false requirement excludes the input from subsequent obligations.

Each expression has a 512-node and 80-level budget. Each query has a
one-second and one-million-unit limit. Solver uncertainty, unsupported
operations and empty domains are incomplete.

[Replay](float_replay.py) checks the wrapper graph against the original
declarations. Floating witnesses use eight or sixteen hexadecimal digits,
and integers use signed decimal text. For a finite value the decimal literal
must compile back to the exact bits. Infinities use signed division by
zero. The marker `nan` denotes a class, constructed by zero divided by zero.
NaN sign and payload are unspecified.
The interpreter must reproduce every preceding clause and the selected
failure. The proof assumes the compiler graph and IEEE operations. It
does not certify native or Wasm lowering, resource limits or approximate
math functions. See the [focused regressions](test_float_contracts.py).

### Verify a list of UTF-8 names

The [manifest example](../../benchmarks/cross-language-v1/ailang/manifest_names.spx)
accepts every name and promises that each starts with `pkg-`. Find the
first bad name with the same trusted solver and private directory as above.

```sh
semaprax verify --contracts benchmarks/cross-language-v1/ailang/manifest_names.spx --solver "$PYTHON" --scratch "$TMPDIR" --explain
```

Exit 3 reports the list and the zero-based index. An empty list passes
`forall` and fails `exists`. Exhausting an existential search gives an
outer clause failure without an invented element index. A bad read in a
predicate records the vector fault and the iteration that attempted it.
The [replay check](list_replay.py) authenticates capacity, every ordered
push, the original checked functions, the trace and the selected status.

The [text-list checker](text_list_contracts.py) admits one pure, explicitly
identified function with a borrowed `Vec<string>` parameter, a boolean
expression body and a postcondition. When the first requirement bounds
`names.len()` by a literal at most eight, each permitted length gets
symbolic elements as described here. Without such a bound the policy must be
[element-local](#prove-an-element-policy-at-every-length).
Later requirements restrict the domain. The optional
entry point follows the same constant rule as the integer list checker.
Direct `forall` and `exists` clauses can use element syntax or a literal
`usize` start through the list length, exclusive. Terms include list length,
checked index reads, equality, literal prefixes, literal containment,
negation, short-circuit booleans and portable index arithmetic. The same
guards protect reads in the body.
For example, the right side of
`names.len() > 0usize && str_starts_with(vec_str_at(names, 0usize), str"pkg-")`
only runs on nonempty lists. Remove the guard and an empty input
demonstrates a body failure before any postcondition. The trace retains
the preceding requirements and the failure has no clause ID.

The solver represents each literal exactly. Each other word belongs to its
longest matching literal prefix, with the empty prefix as fallback. Eight
distinct fresh continuations outside longer matching prefixes suffice to
preserve every equality and inequality in one input. These representatives
are valid UTF-8 and can be replayed directly. Input words have no additional
proof length cap. The profile admits 32 distinct nonempty literals of at
most 255 bytes each, leaving one byte for a fresh continuation. Containment
needles count toward the same limits. The checker does not infer byte lengths.

`str_contains(word, str"..")` takes a literal needle. For example,
`forall word in names: !str_contains(word, str"..")` rejects any two
consecutive dots. That is a substring policy. It also rejects `a..b`, and it
does not normalize paths, decode escapes or resolve links.

Nonempty needles split each class by the exact set of needles a word
contains. A finite automaton tracks the longest literal prefix, the longest
partial needle at the end of the word and the needles already found.
Overlapping matches are therefore retained. Characters absent from every
literal and needle move it identically, so one fresh character stands for all
of them, including those outside the Basic Multilingual Plane. Breadth-first
search visits every reachable state, hence every class of a word of any
length. Appending a fresh character keeps a word in its class and makes it
differ from every literal. Eight such characters supply eight distinct words
per class, enough for every equality pattern in a list of at most eight.
Matching Unicode scalar values agrees with UTF-8 byte search because a valid
needle can only match at a character boundary. Every word contains the empty
needle. The report names this model `utf8_literal_substring_prefix_equality`.

The search stops at 128 classes or 131,072 transitions. It also stops if a
representative exceeds 255 bytes, for example when two long needles must
both occur. These limits give `incomplete`, never a proof over the classes
found so far. A needle that is not a literal is unsupported even when the list
is empty. Other unsupported operations, excluded domains with no admissible
input and solver uncertainty also yield `incomplete`. See the
[focused regressions](test_text_list_contracts.py).

#### Prove an element policy at every length

A package path list needs no artificial length guard. This policy is proved
for every representable list, from empty through 1,048,576 strings, which is
the [vector limit](../../src/vec_ops.rs) on every engine.

```semaprax
module example.paths;
@id("example.safe")
fn safe(names: borrow Vec<string>) -> bool
    requires forall word in names: str_starts_with(word, str"pkg-") && !str_contains(word, str".")
    ensures forall word in names: !str_contains(word, str"..")
{ true }
@id("app.main")
fn main() -> i64 ensures result == 0 { 0 }
```

The [element checker](text_list_elements.py) runs when no leading literal
bound of at most eight is present. It admits two kinds of clause.

- A length clause combines comparisons between `names.len()` and `usize`
  literals with boolean operators. Guarantees may also read `result`. The
  body has the same form without `result`, so it cannot inspect elements.
- An element clause is a direct `forall` over the whole list. Its predicate
  combines equality, literal prefixes and literal containment with boolean
  operators. It may read only the current element. The one other admitted
  read is `vec_str_at(names, names.len())`, which faults in every list.

The checker authenticates the generated loop before using its predicate. The
loop starts at zero, stops at the list length, advances by one and passes the
same list each time. The proof then has two parts.

- **Empty case.** The loop exits before evaluating any predicate.
- **Step.** At index `k` below the length, the earlier element clauses hold for
  `names[k]`. The solver shows for one arbitrary word that they imply the
  current predicate without a fault. The loop advances to `k + 1`. For a
  requirement the step shows only that evaluation cannot fault. Its truth is
  then assumed.

The step is valid at every `k` because the admitted predicate mentions neither
the index as a value nor another element. The loop guard keeps the current
read in bounds. Length clauses never restrict a word and element clauses never
restrict a nonzero length, so the two domains can be solved separately. The
word classes are the same as above.

A word that breaks the step refutes the policy at any admitted nonempty
length. The checker builds a list of the least admitted length. If some
word passes the clause, it fills the list with that word and puts the failing
one last. Adding `requires names.len() > 8usize` to a false policy therefore
reports index 8 of nine elements. The interpreter must reproduce the clause,
the status and every preceding event. A replay holds at most 24 elements and
64 events. Exceeding either gives `unsupported text list replay budget`, not a
verdict. This budget does not restrict proofs.

Both text-list routes give the same reason if the replay wrapper exceeds its
source or graph size limit, or if the interpreter runs out of fuel, call depth
or trace space. The partial trace must match the source, revision and function,
and its events must be a prefix of the expected ones. Any disagreement, a
changed tool or a process timeout refuses the report with exit 2.

Comparisons between elements, other indices, a nonzero start, `exists` and
predicates on the index are `incomplete`, even where a short list would
satisfy them. Use a leading bound of at most eight for those. A domain with no
list is `empty_domain`. If only the empty list is admitted, the result is
`empty_element_domain`, even when every guarantee concerns the length. For
example, contradictory element requirements would otherwise prove
`names.len() == 0usize`. An explicit zero-length requirement is treated alike.
The receipt records the method, the length limit, the admitted reads and the
replay budget under `scope`, and the empty case and step for each clause.
Allocation, fuel and other resource limits remain unproved. See the
[element regressions](test_text_list_elements.py).

### Record inputs and text fields

The input model gives every optional field a separate presence bit.
Signed comparisons cover the entire 64-bit range. For prefix and equality
checks without other searches the solver observes a
string by its UTF-8 byte length and the longest literal prefix it matches,
including the empty prefix. It admits up to 32 distinct nonempty literals of
up to 256 bytes per function. All tested prefixes of a given string are
prefixes of its longest match. Exact equality additionally requires the same
byte length. No normalization or case folding occurs.

Every length at least as large as the selected prefix is possible in the
mathematical model. Append copies of one ASCII character that cannot begin
any remaining longer prefix. There are more candidate characters than tested
literals. Thus the concrete string has the chosen byte length and exactly the
predicted matches. This makes no claim that a real process can allocate
unbounded memory. A counterexample
requiring more than 256 bytes per text field or 4,096 bytes of record
literal remains incomplete. The checker requires a satisfiable precondition
and discharges clauses in order. An empty domain or solver uncertainty
cannot pass. Limits are 32 functions, 128 domain and clause checks,
eight preconditions and eight postconditions per function, 512 expression
visits per function and the existing per-query solver limits.

The checker groups failures by clause or body, including arithmetic and
nested call obligations. The solver uses mathematical integers with signed
64-bit input and operation bounds. An arithmetic expression can fail only
on the selected path. In particular, a skipped right operand of `&&` or
`||` cannot cause overflow. On an unsafe input, the first executed overflow
wins in evaluation order. The [square comparison](../../benchmarks/cross-language-v1/ailang/square.md)
shows how this differs from checking the final inequality alone.

The [replay step](record_replay.py) adds a private wrapper to a copy,
checks that the target graph is unchanged and interprets the call.
The authenticated outcome and ordered contract trace must agree with the
failed precondition, postcondition or arithmetic fault. A clause interrupted by overflow
reports an aborted evaluation. A body overflow runs no postconditions. A replay mismatch refuses the report.
Keep full stdout for `--verify`. A verdict carries its digest and scope.
Exit 0 means every selected contract was proved under these assumptions,
2 means refusal, 3 a replayed counterexample and 4 incomplete coverage.
The proof trusts the compiler graph and solver. It does not verify memory
management, resource limits or generated backends.

On the [mixed record](../../benchmarks/cross-language-v1/ailang/record_fields.md)
the proof returned an empty title, absent count and inactive flag.
On the [permissions example](../../benchmarks/cross-language-v1/ailang/permissions.md)
it returned all three flags true. Both controls were proved. AILANG 1.10.0
with Z3 4.12.5 reached the same conclusions. SEMAPRAX additionally replayed
each counterexample against its own interpreter in the same command.

### Find a failed precondition through two callers

Use `--record-contracts` on [shipping.spx](../../benchmarks/cross-language-v1/ailang/shipping.spx).
The entry function `plan` builds a request. The record function `total`
calls `step` only when the request is enabled. A nonnegative count is an
assumption when proving `step` itself and an obligation at every call.
A disabled request never reaches that call.

The checker proved `step` and replayed the other two failures, starting with
`Request { n: -1, enabled: true }` and `-1`. The latter witness has
`shipping.plan`, `shipping.total` and `shipping.step` in its symbolic stack.
The local interpreter must agree with the predicted sequence of contract
events and failure status. The stack comes from symbolic expansion. The
interpreter trace records contract events, not a physical stack.
Changing the guard to `r.enabled && r.n >= 0` proved all three functions.

The matched [AILANG fixture](../../benchmarks/cross-language-v1/ailang/shipping.ail)
also produced two precondition failures at −1 and one verified helper
with `ailang verify --json --strict shipping.ail` on 1.10.0 and Z3 4.12.5.
For each SEMAPRAX root, expansion admits up to eight live functions,
64 contract events across all explored branches and 512 expression visits
including calls. The wrapper must preserve the graph of every expanded
function. A stale dependency cannot reuse an earlier receipt.

### Literal text searches

To check that a filename ending in `.csv` contains that substring, use
this expression after binding the owned string field to `text`.

```semaprax
if string_ends_with(string_as_str(text), str".csv") {
    string_contains(text, ".csv")
} else {
    true
}
```

The [record regressions](test_record_literals.py) check this implication
and replay a false version that expects `.jpg`. In a full receipt the
root reports `text_model` as `utf8_bytes`. Each field has one symbolic
sequence with one solver character per byte. The checker constrains it
to valid UTF-8, excluding overlong encodings, surrogates and code points
above U+10FFFF. Prefixes, suffixes, substrings, equality and byte length
all observe that same sequence. In three bytes a prefix of `ab` and a
suffix of `ba` therefore force the value `aba`. No normalization occurs.

The compiler supplies the suffix operation as an ordinary function. The
checker verifies the checked parameter modes, conversions, length difference,
nonnegative guard, search operands and equality before modeling a suffix.
Changing the equality invalidates the proof even if the stable ID stays
the same. The helper is included in replay checks. The proof assumes
successful allocation for copies, as indicated by `runtime_limits_proved`
being false.

Containment and suffix checks accept direct literal patterns in acyclic
roots. Computed patterns for these operations, recursive search and
searches inside expanded callees remain
outside the profile. The existing per-function literal and witness limits
apply. Each query has a one-second timeout and a Z3 resource limit of
100,000. Unknown solver results remain incomplete. A refutation must
supply an exact UTF-8 witness and reproduce the failure on the interpreter.

### Computed text and byte positions

The same UTF-8 model compares computed strings by their complete bytes.
It preserves NUL and distinguishes a precomposed `é` from `e` followed by
U+0301. In a direct acyclic record body, guard a join with a bound on the
input. For example, `string_len(text) <= 16777214` leaves room for the two
bytes prepended by `string_concat("é", text)`. The call consumes `text`.
The [concatenation checks](test_record_concat.py) exercise a guard on an
optional payload and replay wrong equal-length results.

The checker must prove the [16 MiB join limit](../../docs/TEXT-TOOLKIT-V1.md#longest-text)
before constructing a symbolic result. A separate integer check drops
sequence-dependent assumptions and considers the current path, including
earlier guards. An insufficient bound or an inconclusive check leaves the
proof incomplete. The 256-byte witness limit never restricts the admitted
input domain. Allocation, total live memory and smaller target-specific
limits are outside this result.

The [position checks](test_record_positions.py) use the first matching
byte offset as a slice endpoint. For a known prefix, an earlier complete
hit remains the first hit in the full text. A miss in the prefix still
requires checking the rest of the text.

```semaprax
if string_starts_with(text, "é:") {
    let at = string_find(text, ":", 0);
    if at >= 0 { string_slice(text, 0, at) == "é" } else { false }
} else { true }
```

- `string_find` returns −1 for a miss. An empty needle at a valid byte
  offset matches there, even inside a scalar.
- `string_slice` checks the range first. An invalid range or search
  offset selects `semaprax.text.v1` code 1. Splitting a UTF-8 scalar
  with an otherwise valid range selects code 2.
- `str_char_at(string_as_str(text), 0usize)` reads one scalar at a byte
  offset. A computed offset such as `usize_from_i64(at + 1)` is also
  admitted. A negative conversion fails before the character read. Missing and interior positions select `semaprax.convert.v1`
  code 1. The v69 profile compares characters for equality or inequality.

The verifier checks arguments in source order and follows lazy conditions.
Only the first executed failure is replayed. A replay must match its
domain, code, function and contract trace.

`string_scalar_at(string_as_str(text), n)` instead numbers Unicode scalars
from zero. The [position regression](test_record_positions.py) checks
multibyte characters, embedded NUL, missing ordinals and a wrong result.
For a direct read from a bound string, the verifier compares the complete
generated helper graph with a fresh compiler probe. The current path must
fix the text to a concrete UTF-8 value of at most 256 bytes. The ordinal may
be symbolic. A negative or missing index gives −1. Unresolved symbolic text,
recursive operations and searches inside expanded callees remain outside
this profile.

### Optional text comparisons

Use the same commands with [record_text.spx](../../benchmarks/cross-language-v1/ailang/record_text.spx).
Only a title of `Some("éclair")` can falsify the faulty clause. Its prefix
is `é`, while the faulty test looks for `e`. The control uses the correct
prefix. On macOS arm64 the SEMAPRAX checker and AILANG 1.10.0 with Z3 4.12.5
proved the control and found the same counterexample. To reproduce the
[AILANG example](../../benchmarks/cross-language-v1/ailang/record_text.ail)
run `ailang verify --json --strict record_text.ail` from the fixture directory.
The SEMAPRAX interpreter confirmed the failed clause. The
[text regressions](test_record_text.py) also check an embedded NUL, overlapping
prefixes, absence versus empty text, edited evidence and a replay disagreement.

### Does a record contract permit two results?

After all selected functions prove, add `--unique-result ID` to
`--record-contracts`. Select a record with plain `i64` or `bool` fields
and a scalar result, or a supported tuple signature. Use direct projections
and scalar expressions in the clauses. For a tuple result, each of the two
possible answers has independent fields. The [reverse-pair test](test_record_unique.py)
shows that a contract specifying only the first field permits two answers.
The witness includes both ordered answers and the stable IDs of all
`differing_fields`. Ambiguity describes the contract and can coexist with
a proved body. The implementation body retains the ordinary record profile.

For example, consider the [classifier](test_record_unique.py) with
`ensures result == (p.enabled && p.count > 0)`. This has exactly one answer
for every input. Replacing just the guarantee with `ensures result == result`
still passes the body check. The uniqueness check exits 3 and supplies one
record with both `false` and `true` as permitted results. A signed answer
that overflows while evaluating a guarantee cannot count as a second answer.

The [extra check](record_unique.py) uses a shared input and independent
result symbols. A concrete graph evaluator checks both answers without Z3,
substituting each in turn for the body while retaining the original
preconditions and postconditions. This checks what the specification
permits. Only the ordinary checker verifies the authored body.
`--verdict` keeps the decision and omits the witness.
The [uniqueness statuses](#unique-results-after-induction) apply. An empty
domain blocks the extra check.

## Explain a failed check

Use `--explain` with one `--source` or `--rust-source`. For example,
the [retry policy](../../examples/calculator-rust/inline-functions/retry.rs)
accepts status 599 during the first three attempts when retries are enabled.
Try excluding 599 from the implementation and keeping the guarantee.
Use the [inline tools](#prove-semaprax-inside-a-rust-file) and environment
described above. Both checker invocations should exit 3.

```sh
DIR=$(mktemp -d "$TMPDIR/retry.XXXXXXXX")
sed 's/500\.\.=599/500..=598/' examples/calculator-rust/inline-functions/retry.rs > "$DIR/retry.rs"
set -- --compiler "$SPX" --scratch "$DIR" --rust-source "$DIR/retry.rs" \
  --inline "$SEMAPRAX_INLINE" --builder "$SEMAPRAX_INLINE_BUILDER"
"$PYTHON" -IB scripts/graph_review/verify_contracts.py "$@" > "$DIR/full.json"
"$PYTHON" -IB scripts/graph_review/verify_contracts.py "$@" \
  --verify "$DIR/full.json" --explain --max-bytes 512
```

A local run printed the following.

```text
SEMAPRAX only — refuted
'math.main' — proved 3 obligations
'math.retry' — refuted at ensures #1 (false == true) with code=599, attempt=1, enabled=true
```

The generated entry passed its own checks. The module failed because
`retry` returned false where its guarantee requires true. Restore the
inclusive endpoint in the pattern. Other solver builds may select a
different attempt. To inspect an ambiguous contract, use
`--unique-result ID` with `--explain` to see both permitted answers.

For acyclic scalar calls, a direct comparison can show both operands.
The checker observes values during a fresh concrete graph replay and
requires the failure, events and outcome to match. It never evaluates
a skipped operand separately. A nested failure names the actual callee
and clause. Inputs belong to the root call. Arithmetic traps retain
their status code. An incomplete solver query supplies no confirmed
failure. The [source](test_contract_explain.py) and
[inline](test_inline_explain.py) regressions cover these distinctions.

On December 30, 2026 the full refutation above used 5,906 bytes and
2,639 o200k_base tokens. Replaying with `--verdict` used 342 bytes and
116 tokens. Replaying with `--explain` used 157 bytes and 47 tokens.
Counts include the final newline and use tiktoken 0.12.0. Tool digests
affect the JSON counts. The explanation is for reading. Save the full
report to verify it again. As with other projections, runtime limits
remain outside proof scope.

## Check for a second scalar answer

Use `--unique-result ID` to check a scalar contract and the entire
module in one invocation. For example, a cancelled request must stay
cancelled even when its old ticket completes. A proof that the body
satisfies the contract would also pass if the contract allowed both
a cancelled and a visible result.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source examples/request-web/requests.spx \
  --unique-result requests.step
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/combined.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/combined.json" \
  --verdict --max-bytes 512
```

Select a single `i64` or `bool` function in a monomorphic scalar module.
For [inline Rust](#prove-semaprax-inside-a-rust-file), add the option
to the `--rust-source` command with the embedded function ID. Host
bytes and tools remain bound by the receipt. The Rust caller is outside
the proof. Scalar induction permits [rank selection](#choose-the-countdown-parameters)
in the same command. Batch inputs are excluded.

After module success, [the checker](scalar_unique.py) gives two distinct
result symbols the same inputs. Both answers must pass every guarantee
safely. Only the result symbol changes, including in the safety terms.
The query uses direct SMT under the ordinary timeout and resource limits.
Neither the recursive body nor the countdown loop needs to run again.
If both answers are possible, the concrete evaluator substitutes each as
the return value and checks the ordered contracts. The witness contains
`args` and `answers`. This is a specification ambiguity. It does not show
that the actual implementation produces two outputs. Statuses and exit
codes follow the table below. [Scalar tests](test_scalar_unique.py) and
[inline tests](test_inline_unique.py) exercise both outcomes.

On December 30, 2026 the request example proved all 16 obligations and
uniqueness. Compared with running module verification and
`refinement.py --bitwise --root requests.step` separately, the combined
receipt avoids a duplicate body proof. Both routes replayed their full
receipts. Counts sum each command's output including the final newline
using tiktoken 0.12.0 and local compiler SHA-256 prefix `9e42ffeed496`.

| Output | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Two full receipts | 13,201 | 5,616 | 5,536 |
| Combined receipt | 6,564 | 2,714 | 2,672 |
| Two replay verdicts | 610 | 210 | 212 |
| Combined replay verdict | 339 | 110 | 109 |

These measurements cover one unique result. For a comparison of actual
and permitted answers or a proposed witness, use [refinement](REFINEMENT.md).

To compare existing generated files with the proved module, use the
[Web and mobile export checker](../../examples/mobile-bindings/README.md#verify-a-shared-web-and-mobile-export).

## Check for a second variant answer

In [variant-calls.spx](variant-calls.spx), `make(0)` returns `Choice::None`.
The contract also permits `Choice::Some { value: 0 }`. All three functions
meet their guarantees. A caller relying on a unique answer needs a stronger
specification. Use the same compiler, Python and private scratch directory
as above. Both commands below return 3 for this example.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/variant-calls.spx" \
  --unique-result choice.make
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/make.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/make.json" \
  --verdict --max-bytes 512
```

Change the Some guarantee in a private copy from `n == x` to
`n == x && x != 0` and check that copy with a fresh receipt. This excludes
the second answer and leaves the function body unchanged. The solver now
establishes uniqueness for every signed 64-bit input.

Select one stable function ID with a flat Copy variant result in a single
monomorphic source module. For recursion, also select
[`--variant-induction`](#unique-results-after-induction). The uniqueness
query admits up to 64 scalar slots across inputs and candidate results,
including tags and all payloads. The checker
first verifies the whole module, including nonempty domains. It then asks
whether any admitted input allows a safely checked answer that differs in
its constructor or any field of the active constructor. Inactive storage
and multiple encodings of the same constructor cannot distinguish answers.

The full and compact reports include `uniqueness` with the selected `id`,
`status` and a nullable `witness`. Verdicts keep the ID and status only.

| Status | Meaning |
| --- | --- |
| `unique` | No second answer in the checked graph model. Exit 0. |
| `ambiguous` | Exit 3 with arguments and two permitted answers. Individual function proofs may all pass and the verdict's `unproved` list may be empty. |
| `unknown` | The extra solver query was inconclusive. Exit 4. |
| `blocked` | The module proof failed or was incomplete. Its exit status is preserved. |

For acyclic modules a separate concrete graph evaluator executes the original
body and checks the alternative against the same ordered requirements and
guarantees. The witness contains `args`, `actual` and `alternative`.
It refuses a disagreement. This establishes that a second value satisfies
the contract for that input. It does not construct another implementation
or establish a runtime resource bound. The compiler, graph translation,
concrete evaluator and solver remain trusted. See the [focused tests](test_variant_unique.py)
and [receipt sizes](../../benchmarks/cross-language-v1/rattle/README.md#tagged-answers).

### Unique results after induction

A proof that every recursive call returns an allowed value can still
leave a caller with several permitted outcomes. Check the [shift
countdown](variant-bit-countdown.spx) with both options together.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/variant-bit-countdown.spx" \
  --variant-induction --unique-result clock.down
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/clock.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/clock.json" \
  --verdict --max-bytes 512
```

The [inductive proof](#induction-over-variant-payloads) must pass for
every function first. The second query shares one input between two
fresh results. Both must satisfy every guarantee safely. For example,
an answer that reaches division by zero cannot count as a second answer.

The original contract determines the tag and any active count.
In a private copy, change only `Clock::Idle {} => false,` to
`Clock::Idle {} => true,`. Now input Idle permits Idle and Tick(0).
Both functions still pass. The combined command exits 3 and the witness
contains `args` and an unordered pair of `answers`. The
[concrete checker](variant_unique_replay.py) rechecks each proposal
against the original clauses without running the recursive body.
Neither answer is labeled as an observed return.

This option requires a single source file and the induction profile.
Ordinary bounded expansion cannot establish this result. The
[regressions](test_recursive_unique.py) include a contract with two
answers only at the largest signed count. See the [paired
measurement](../../benchmarks/cross-language-v1/rattle/README.md#recursive-answers).

## Prove SEMAPRAX inside a Rust file

The [status example](../../examples/calculator-rust/inline-functions/proved.rs)
embeds a private classifier and an exported wrapper in Rust. Both promise
an exact value for every signed code and both values of the guard.
Supply absolute paths to the trusted
[inline helper and SDK builder](../../crates/semaprax-inline/README.md#run-the-example)
as well as the compiler and Python environment above. Choose a fresh
receipt path inside the private scratch directory.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" \
  --rust-source examples/calculator-rust/inline-functions/proved.rs \
  --inline "$SEMAPRAX_INLINE" --builder "$SEMAPRAX_INLINE_BUILDER"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/inline.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/inline.json" \
  --verdict --max-bytes 512
```

The checker sends the Rust file to `semaprax-inline preview --source` in
a private directory. The trusted helper first submits the module to the
SDK. After admission the checker uses the exact emitted bytes, including
the private helper and generated entry. The full report binds
`input.rust_source` to the entire Rust file and `input.source` to the
extracted module. It records both executable digests in `tools.inline`
and `tools.builder`. Even a Rust comment edit invalidates a saved receipt.

For a [file-backed host](../../examples/request-web/README.md#call-the-same-reducer-from-rust),
pass `--module path/to/file.spx` once with `--rust-source`. Select a
regular file within the 1 MiB review limit. A symlink at the file is
refused. The checker copies the file into private scratch space, requires
an exact SDK preview and checks both original files for drift. The full
report identifies this route with `input.source_kind` set to `file`.
The original host and module digests both participate in replay. The
check assumes a trusted local filesystem and stable parent directories.

All three JSON projections carry `scope: inline_semaprax_only`. The
human explanation starts with `SEMAPRAX only`. The proof covers
the embedded SEMAPRAX functions. It does not check the Rust caller, the
native bridge, build scripts or the behavior of a linked binary. The
verification command never invokes Cargo or runs user Rust. Use the
separate [native replay](../../crates/semaprax-inline/README.md#prove-the-embedded-functions)
to check the linked example.

This route accepts one Rust file up to 17 MiB and a pure scalar module
up to 1 MiB. Imports, permissions, owned signatures, variants, batch
inputs and variant induction are excluded. Existing solver and replay
limits apply. A missing user guarantee stays incomplete. A refuted
guarantee must reproduce through the SEMAPRAX interpreter.

Use [inline refinement](REFINEMENT.md#review-embedded-semaprax-in-rust)
to compare two Rust hosts or check whether one embedded contract allows
a second result.

### Signed bounds in Rust

Use [extrema.rs](../../examples/calculator-rust/inline-functions/extrema.rs)
as the `--rust-source` above. The variable clamp agrees with its three
branches for all ordered signed bounds. Removing the ordering condition
allows inverted bounds and the equivalence fails. The other function
proves an output magnitude capped at 42 for all signed samples.
[Editing only its body](test_inline_contracts.py) to cap positive values
at 41 rejects the old receipt and yields a replayed postcondition failure.
The local run proved seven authored obligations and three for the
generated entry. Full and replayed verdict output used 2,438 and 99
o200k_base tokens respectively with tiktoken 0.12.0. These counts
include revision-specific digests.

### Match predicates in Rust

Use [predicates.rs](../../examples/calculator-rust/inline-functions/predicates.rs)
for `--rust-source` with a fresh receipt. Its two match predicates check
the input domain and the result separately. Every nonnegative input is
admitted. Negative inputs require `enabled`. For an enabled caller,
input 9 must return 42 and input 10 must return zero.

The local run proved four obligations for `math.category` and three for
the generated entry. The full receipt used 2,299 o200k_base tokens
and the verified verdict used 108 with tiktoken 0.12.0. Counts include
revision-specific digests. The [regression](test_inline_contracts.py)
changes only `x < 10` to `x < 9` in the body. The old receipt fails
verification. A fresh check finds `(9, true)` and the interpreter
reproduces the postcondition failure. The Rust host is outside the proof.

### Membership in Rust

Use [membership.rs](../../examples/calculator-rust/inline-functions/membership.rs)
as `--rust-source` with a fresh receipt. Its body checks a range and a
single code under one guard. The separate postcondition states the
accepted set without division. The check covers every signed code and
both flag values, including the case where zero skips the division.
The local run proved three obligations for `math.accepted` and three for
the generated entry. The receipt and verified verdict used 2,275 and
110 o200k_base tokens respectively, including revision-specific digests.

The [regression](test_inline_contracts.py) reduces the endpoint from
299 to 298 in the body alone. It rejects the stale receipt and confirms
the failure at `(299, true)` by interpreter replay. Only the embedded
SEMAPRAX is in proof scope. A [separate linked run](../../crates/semaprax-inline/README.md#test-membership-in-a-pattern)
checked the Rust boundary on ten inputs with both flag values.

### Retry policies in Rust

Use [retry.rs](../../examples/calculator-rust/inline-functions/retry.rs)
as `--rust-source` with a fresh receipt. Its body matches status and
attempt together. The postcondition describes the allowed combinations
using comparisons and no division. All six obligations proved locally,
including three for the generated entry. The 5,042-byte receipt took
2,271 o200k_base tokens. Its verified verdict took 106.

[Changing only the last status](test_inline_contracts.py) from 599 to
598 invalidated the old receipt. Fresh interpreter replay confirmed a
failure at code 599, attempt 1 with retries enabled. Any attempt from
zero through two exposes this edit. Proof covers the embedded module.
The [linked comparison](../../crates/semaprax-inline/README.md#test-several-values-together)
exercises the caller separately.

### Arithmetic over a match in Rust

Use [operand.rs](../../examples/calculator-rust/inline-functions/operand.rs)
as `--rust-source` with a fresh receipt. The body adds two to a guarded
match. The guarantee specifies the complete result using an exclusive
upper bound of 300. Three obligations for `math.score` and three for the
generated entry passed. The full receipt used 2,281 o200k_base tokens
and the verified verdict used 101, including revision-specific digests.

The [regression](test_inline_contracts.py) changes the inclusive endpoint
in the body from 299 to 298. Receipt verification rejects the edit.
A fresh check finds `(299, true)`, and the interpreter reproduces the
postcondition failure. The [linked callback test](../../crates/semaprax-inline/README.md#use-a-match-in-an-expression)
checks Rust effects separately. The proof covers only embedded SEMAPRAX.

### Computed scalar matches

In the [inline commands above](#prove-semaprax-inside-a-rust-file), replace
`proved.rs` with [lowbits.rs](../../examples/calculator-rust/inline-functions/lowbits.rs)
and use a fresh receipt. Its `match value & 3` must produce 10, 20, 30
or 42 according to the low two bits for every signed 64-bit input.
The emitted graph has one binding for the selector. The guarantee
uses explicit comparisons.

Local replay for #3661 proved three obligations for `math.apply` and
three for the generated entry. The 5,030-byte receipt took 2,254 tokens
and the 316-byte verified verdict took 98 (tiktoken 0.12.0, o200k_base,
including newlines). The receipt binds the tools, host and extracted
source. Sizes can vary with those identities.

The [paired regression](test_inline_refinement.py) gives both versions
the same weaker range guarantee and changes the selector to
`(value ^ 1) & 3`. Both versions admit the same inputs and results,
yet interpreter replay confirms a different return. Editing the mask
expression again invalidates the receipt. The separate
[linked callers](../../crates/semaprax-inline/README.md#match-a-computed-value)
cover the Rust side and callback order.

### Signed range matches

Use [ranges.rs](../../examples/calculator-rust/inline-functions/ranges.rs)
in place of `proved.rs` in the [inline commands](#prove-semaprax-inside-a-rust-file).
The embedded classifier handles two disjoint ranges under a shared
guard. The guarantee checks that guard first. Local replay for #3662
proved three obligations for the classifier and three for the generated
entry, covering every signed word and both guard values. A separate
[linked run](../../crates/semaprax-inline/README.md#match-a-range)
checked the two signed extrema, transitions at each bound and guard
fallthrough. Editing just the inclusive endpoint invalidated the bridge.

For one-sided ranges, use [tails.rs](../../examples/calculator-rust/inline-functions/tails.rs).
The helper built for #3680 with a cached SDK builder and compiler
proved three obligations for `math.classify` and three for the generated
entry. The contract covers every `i64` and both values of `enabled`.
The [regression](test_inline_contracts.py) edits `..=0` to `..0` and
checks rejection of the old receipt. Fresh checking finds `code = 0`,
`enabled = true`. The interpreter reproduces the postcondition failure.
This verifies embedded SEMAPRAX. The Rust host is exercised separately
with `bash scripts/opt3526.sh --tails-only`.

### Match results in local bindings

Use [match-reuse.rs](../../examples/calculator-rust/inline-functions/match-reuse.rs)
as the Rust source in the [inline commands](#prove-semaprax-inside-a-rust-file).
The embedded function selects a weight from the low two bits of a signed
word. It adds that weight to itself. For every signed word, the contract
requires 0, 14, 28 or 42 according to those bits.

On arm64 macOS the rebuilt inline helper with a cached compiler and SDK
builder proved three obligations for `math.priority_score` and three for
the generated entry. Exact replay returned a 316-byte verdict in 109
tokens versus 5,048 bytes and 2,265 tokens in full (tiktoken 0.12.0,
o200k_base, including digests and newlines).

The [focused regression](test_inline_contracts.py) changes `1 => 7` to
`1 => 8` in a private copy. It requires stale receipt refusal and then
a fresh postcondition counterexample with low bits 01. The interpreter
replayed input 1 locally. The proof covers only the embedded SEMAPRAX.
[Linked callers](../../crates/semaprax-inline/README.md#reuse-a-match-result)
exercise native execution separately.

## Bounded affine loops

[The example](contracted-fold.spx) declares that the seed and result
are 32-bit residues. The caller asks a stronger question. Does combining
the two calls in this order produce exactly 2,552,465,940? A range alone
cannot settle that question. The checker derives an exact formula from
the loop body and instantiates it twice.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/contracted-fold.spx"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/folds.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/folds.json" --verdict --max-bytes 512
```

The `affine_calls` engine recognizes the [fixed countdown](FOLD-PROOF.md#why-the-formula-holds)
in an acyclic scalar v15 module. Each step may add the decremented
counter or a nonnegative literal. The leaf can have call-free contracts.
For each candidate the checker asks whether a seed can safely satisfy
all preconditions and fall outside the residue interval. Only an
unsatisfiable answer admits the formula. The checker still verifies
precondition safety in order and checks that some input is admitted.
Unsafe steps, wider domains and unmatched updates leave the loop unproved.

The full receipt records the coefficients and intermediate bounds under
`affine_fold`. The [lowerer](fold_contracts.py) reduces the widened product
and offset before converting back to i64. A power-of-two modulus needs
only the low bits. Each call checks its arguments, the callee's preconditions,
body safety and guarantees. The callee is also checked independently over
its declared domain.

A proposed failure must pass [direct iteration](fold_replay.py) and the
interpreter trace check. Concrete evaluation shares a 10,000-step budget
across the call tree. Hitting this limit leaves the obligation incomplete.
It cannot turn a countermodel into a confirmed failure. The proof does
not establish runtime fuel, native optimization or backend equivalence.

Use [affine refinement](REFINEMENT.md#review-affine-countdowns) to
check whether one contract uniquely specifies the result or compare
the guarantees and actual returns of two countdowns.

### Caller-supplied loop counts

[This module](runtime-fold.spx) adds contracts to the
[three countdowns measured against Bend](../../docs/BEND2-REVIEW.md#caller-supplied-counts).
The final call uses the first answer as its seed and adds the second
answer to its count. The checker proves that the module returns
`155020` and that the loop returns a residue for every admitted input.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/runtime-fold.spx"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/runtime.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/runtime.json" --verdict --max-bytes 512
```

The two mutable locals must start from distinct `i64` parameters.
Parameter and binding order can vary. The preconditions must imply
`0 <= seed < m` and `0 <= steps <= 16777216`, where the literal modulus
m is positive and at most 2³². The product and unreduced sum must fit
in signed arithmetic across that whole interval. The receipt gives
the parameter positions and the count interval. A single pair of
coefficients would describe just one count.

For a symbolic count, the checker considers blocks of 2²⁴ steps down
to one step. At a selected block of length h, the larger powers have
already been consumed. The remaining counter is therefore the original
count modulo 2h. The [exact formula](fold_contracts.py) applies that
block with the remaining counter, including the decrement before the
first update. A constant count uses the fixed-length formula directly.
Both forms reduce the result into the residue interval. When these
bounds decide a signed comparison, the checker still checks both
operands for failure. Overlapping ranges retain the symbolic comparison.

All eight obligations proved locally with compiler digest
`9e42ffeed496`. With tiktoken 0.12.0 the full receipt took 2,335 tokens
under `o200k_base` and 2,305 under `cl100k_base`. The verified verdict
took 98 under each. These counts include the final newline and can
change with tool digests. The [live tests](test_runtime_fold_contracts.py)
also exercise stale evidence, a false short result, a negative count
inside a comparison and the concrete replay limit. These checks cover
source semantics. The native shortcut has separate execution tests.

## Guarded scalar matches

[The HTTP example](status-match.spx) classifies every signed 64-bit input.
It gives three common success codes priority over the general 2xx rule.
A separate caller checks nine results including 199, 299, 300 and both
signed extremes. Run a fresh proof and check its saved receipt as follows.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/status-match.spx"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/status-proof.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/status-proof.json" --verdict --max-bytes 512
```

For pure scalar v16 modules, the [translation](scalar_matches.py) covers
`i64` and `bool` selectors and results in bodies and contracts. It stores
the selector once, even when the last arm ignores it. An arm may test a
literal, up to 32 literal alternatives, a whole-value binding or a
wildcard. Each of the 1–32 arms has its own scope. Only a matching pattern
can run its guard. A false guard continues at the next arm. The final
arm must bind or ignore the value without a guard, even for booleans.

The checker rejects duplicate binding identities and checks coverage
before calling Z3. It counts original expressions before dropping
statement-free scopes. Expansion still has a 512-expression limit per
root. Recursive calls still need the [induction rule](INDUCTION.md#induction-rule).
Generic matches, mixed scalar and variant patterns and owned arms remain
outside this profile. See [the language rules](../../docs/REFUTABLE-MATCH-V1.md).

The [standalone checks](test_match_commands.py) compare obligations and
replayed failures from both proof commands with the module checker.
[Additional cases](test_scalar_matches.py) exercise guarded division,
a failing selector, a callback-free local call evaluated once, graph
changes and contracts written with matches.

## Choose the countdown parameters

A countdown can carry signed data that has nothing to do with termination.
For example, [`limit(n, x)`](test_signed_extrema.py) decrements `n` and
keeps `x` unchanged. The default [induction rule](INDUCTION.md) checks
both signed coordinates and reports an incomplete proof for negative
`x`. To prove descent on `n` alone, use the same local setup as above.

```sh
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$SOURCE" --rank-prefix 1
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/rank.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/rank.json" --verdict
```

Supply `--rank-prefix N` once for a single recursive scalar source module.
The first N signed parameters in declaration order form the rank, skipping
Booleans. N ranges from 1 to 4. Every recursive group uses the same width.
For `(rows, enabled, column, data)`, width 2 selects parameter indices
`[0, 2]`. Every reached recursive edge must have nonnegative selected
coordinates on both sides and strictly decrease the tuple lexicographically.
The column may reset after a row decrease. A short signature or a stalled
tuple leaves the proof incomplete. Ignored parameters still participate
in argument evaluation and every contract check.

The full report records `rank_prefix` and each row's selected indices.
Compact and verdict output retain the selected width. Changing it
invalidates a saved receipt. [Focused checks](test_rank_prefix.py) include
mutual recursion and a stalled counter whose ignored payload decreases.

## Scalar word helpers

For acyclic scalar modules in graph v10, v15 or v16, the `calls` engine
recognizes [signed AND, OR and XOR](BODY_PROOF.md#checked-bitwise-arithmetic)
as well as [complement and checked shifts](../../docs/NUMERIC-FUNCTIONS-V1.md#bit-operators).
A client can call a masked arithmetic helper and rely on its checked
result. The verifier expands the helper at the call site and also checks
the helper separately on its whole admitted domain. It checks both
operands of binary operations and the argument of a unary operation,
including expressions whose bits a mask clears.

The same profile includes `i64_min`, `i64_max` and `i64_abs`. Both
arguments of an extremum run left to right, even when the first determines
the result. Magnitude of the minimum signed integer selects
`semaprax.arithmetic.v1` code 8. The symbolic lowering distributes
magnitude through at most two nested selections to expose constant
bounds. A minimum or maximum also distributes over one prior selection
on the left. Both transformations retain the original safety conditions,
including the minimum check. The [signed examples](test_signed_extrema.py) prove two ways of
limiting magnitude to 42 and replay an incorrect cutoff of 41.

For an inconclusive postcondition in the acyclic scalar word profile,
the checker first tries the known domain input for a concrete failure.
If still undecided, it retries the complete query once with direct SMT.
The new solver gets the same time and resource limits. A counterexample
still requires replay. After a second unknown it can [evaluate bounded
inputs](CALL_PROOF.md#evaluate-inputs-after-an-unknown). If that is also
inconclusive, later guarantees stay blocked. The
[request reducer](../../examples/request-web/README.md) checks an earlier
guarantee before exposing a wrong cancellation at the next clause.

[Replace one packed byte](packed-byte.spx) takes a signed word, a lane
from 0 through 7 starting at the low byte, and a value from 0 through 255.
Its first guarantee extracts the new byte with a logical right shift.
The second masks out that byte and proves every other bit unchanged.
A caller reads the byte with an arithmetic shift and a mask. Its lazy
guard keeps an out-of-range lane from reaching the helper.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/packed-byte.spx"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/packed-proof.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/packed-proof.json" --verdict --max-bytes 512
```

All three shifts require a count in 0 through 63 on every executed path.
An unsigned comparison against 64 also rules out negative signed counts.
Left shifts discard high bits. Arithmetic right shifts repeat the sign
bit and logical right shifts fill with zeros. The independent evaluator
checks the count after evaluating both arguments in order. An invalid
count yields `semaprax.convert.v1` code 1. The [live tests](test_word_shifts.py)
check that failure against the interpreter, refute a false signedness
claim and check a recursive summary containing complement and shift.
The [standalone body checker](BODY_PROOF.md#checked-bitwise-arithmetic)
and [contract comparisons](REFINEMENT.md#compare-bitwise-results) also
support these operations.

Only user functions appear in the dependency list. A call inside a
builtin argument still creates a dependency. The inventory rejects an
ambiguous builtin identity, a malformed signature or an unknown call.

Acyclic monomorphic modules with flat Copy variants in graph v10 or
v16 can also use these operations. This includes [local payloads](test_local_variant_words.py),
[arguments and results](test_variant_word_calls.py) and the alternate
result checked by `--unique-result`. For example, [low_byte](variant-words.spx)
returns a tagged byte. Requiring the right tag alone leaves a choice of
payload. See the [replayed example](../../benchmarks/cross-language-v1/rattle/README.md#tagged-word-results).
A skipped guard cannot fault. Constructing a payload still evaluates a
checked shift even if a wildcard immediately discards that payload.
The default bounded expansion still refuses word operations in recursive
variant modules. The explicit `--variant-induction` route accepts them in
its supported structured profile.

In ordinary recursive scalar modules, `verify_contracts.py` also accepts
these operations in bodies, preconditions and guarantees. For example,
the first guarantee `ensures result == i64_bit_and(x, 255)` tells callers
the exact low byte for every admitted input. Each caller must establish
the callee's preconditions and the safety of that expression. The callee
must prove the guarantee on its own domain. A summary cannot refer to
`result` on the right, even inside a mask.

User calls in a body still generate dependency or descent obligations
when nested in either operand. Contracts cannot call user functions,
including through a builtin argument. The standalone
[prove_induction.py](INDUCTION.md) supports the same ordinary scalar induction
profile, including these operations and independent concrete replay. Generic
profiles and default bounded variant expansion retain their earlier restrictions.

For example, consider a function with `requires n >= 0` and
`ensures result == 0`. The [recursive regression](test_verify_contracts.py)
returns zero at zero. Its other branch computes
`i64_bit_and(i64_bit_or(down(n - 1), 0), i64_bit_xor(0, -1))`.
Changing the operand to `down(n)` blocks strict descent. An overflowing
addition in the base case still fails when AND clears every output bit.

The [live tests](test_verify_contracts.py) extract the exact
`std.num.overflow.wrapping_mul_add_u32` declaration, prove its range
through two caller levels and compare standalone and batch results.
An overflowing operand under a zero mask fails at the addition. A
bit-flipping helper with a false guarantee fails at its own postcondition
inside the caller's OR. Independent graph evaluation and the interpreter
trace must agree about the first failure. These checks cover source
contracts under the solver assumptions. They do not prove generated
machine code or physical resource limits.

## Variant parameters and results

Run the same commands with [variant-calls.spx](variant-calls.spx) as the
source. The verifier automatically selects [`variant_calls`](variant_calls.py)
for an acyclic module with a variant in an ordinary function signature.
Here `make` returns a `Choice`, `step` accepts it, and `main` calls both.
Each function is also checked independently. Although `main` only constructs
`Some(5)`, the verifier must cover `None` and every signed payload of `Some`
when checking `step`. Changing the negative arm to return zero exposes a
failure that the example caller cannot reach.

Each variant input gets a symbolic tag and a typed slot for every declared
payload field. An unsigned tag outside the case range denotes the last
case, so every bit pattern denotes a valid case and every case is reachable.
Only a matching arm can access its case's slots. Preconditions may restrict
that domain. The checker separately verifies that their conjunction admits
some input. Conditionals and matches select a result's tag and payloads
together. The solver checks the safety of every executed argument and
payload expression, including discarded fields, and of every reached guard.
Concrete replay evaluates fields and arguments from left to right and
checks the first failing operation against the interpreter trace.

Variant witnesses in `args` carry the declaration ID, case ID and active
field IDs with scalar literal strings. For example, a witness for `step`
can be `{"variant":"choice.type","case":"choice.some","fields":{"choice.value":"-1"}}`.
The interpreter CLI takes scalar arguments. For a variant signature the
verifier builds a fresh zero-argument wrapper using validated literals and
checked names, checks the original graph functions and variant layouts
again, and requires exact trace agreement (`interpreter_wrapper`). A
variant return is discarded by a wildcard match after the call completes.
Any mismatch refuses the report.

### Group cases under one guard

Use [variant-groups.spx](variant-groups.spx) as the input to the
[single-file command](#a-checked-example). The classifier scores
three colors alike when enabled. The guarantee specifies each color
separately. The verifier checks all four cases with both values of the
flag, even though the caller selects only Green.

```text
match kind { Kind::Red {} | Kind::Green {} | Kind::Blue {} if enabled => 1, _ => 0, }
```

Both local values and function signatures support this
[case-or pattern](../../docs/RECORD-INVARIANTS-V1.md#or-patterns-over-payload-free-cases).
A group must contain at least two distinct cases from the scrutinee's
variant. Each must have an empty payload. The verifier checks the
declared layout as well as the fields in the pattern. It tests the
selected tag before checking the shared guard. A false guard continues
at the next arm. An arithmetic failure in a reached guard stops the
match. Guarded groups and guarded wildcards contribute no coverage.

The [local tests](test_local_variant_groups.py) cover an inactive
division by zero and a reachable one. The [call tests](test_variant_group_calls.py)
replay a false postcondition on the second alternative. A separate
`--unique-result` check shows why grouping matters in a guarantee.
Allowing either A or B admits B even when the implementation always
returns A. Requiring A restores uniqueness. See the [source and receipt
counts](../../benchmarks/cross-language-v1/rattle/README.md#grouped-variant-cases).

## Induction over variant payloads

The [inductive example](variant-induction.spx) accepts every nonnegative
i64 Tick and the nullary Idle constructor. Its entry calls the function at
64. The ordinary expansion engine leaves this example incomplete. Use the
explicit induction option to check the recursive step independently of
the number of runtime calls.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/variant-induction.spx" --variant-induction
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" > "$TMPDIR/inductive.json"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" --verify "$TMPDIR/inductive.json" --compact --max-bytes 2048
```

[The bit countdown](variant-bit-countdown.spx) replaces the decrement with
`i64_ushr(n, 1)` and starts at `9223372036854775807`. On the nonnegative
payload domain the shift strictly decreases each positive value. The
guarantee preserves the tag and requires zero for a Tick. Changing the
shift to zero blocks the descent proof. Shifting by 64 gives a conversion
failure on a positive payload. To reproduce the proof and replay, run

```sh
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/variant-bit-countdown.spx" --variant-induction
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" > "$TMPDIR/bit-inductive.json"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" --verify "$TMPDIR/bit-inductive.json" --verdict --max-bytes 512
```

The [inductive lowerer](induct_variants.py) requires a recursive module
with a Copy variant in a function signature. Contracts admit the supported
word builtins. The checker rejects user calls in contracts, including
calls nested inside a mask. Each user call site in the body gets its
own symbolic result. A function's parameters
and all the abstract results together may occupy 64 scalar slots including
tags and inactive fields. The following steps apply to each function.

1. Establish that the admitted input set is nonempty. Check argument
   evaluation, callee preconditions and body safety for arbitrary abstract
   results. This conservative step can leave a safe body incomplete.
2. Derive when each call is selected from its guarded safety expression.
   The rank is a tuple in parameter order. Each i64 contributes itself.
   A variant contributes the active case's i64 fields in declaration order.
   Ignore booleans. Pad each case on the right with zeros up to the largest
   integer field count in that variant, with a minimum width of one. Inactive
   fields cannot affect the rank. The report lists each contributing
   parameter position once. On every selected recursive edge the caller
   and callee tuples must have equal positive length, have only nonnegative
   values and decrease lexicographically.
3. Use each selected callee's postconditions to check the caller's
   guarantees. A summary is conditional until all mutually reachable
   functions and their transitive dependencies pass. Unreachable arms,
   including their summaries, cannot constrain the result.
4. Decode any solver countermodel back into source arguments. An abstract
   return can be permitted by a weak summary yet never occur. Only a
   concrete fault confirmed by graph evaluation and an interpreter trace
   earns a refutation. Failed descent leaves the proof incomplete.

For a [nested countdown](variant-grid.spx), substitute `variant-grid.spx`
in the command above. Each call within a row reduces the column count.
At column zero, a new row reduces the row count and resets the column
count to three. The intermediate Boolean field must survive every step.
The two integer fields range independently from zero through i64 MAX.
The proof also covers the empty case. Replacing `c - 1` with `c` leaves
an unproved step. Replacing it with `c - 2` exposes a precondition
violation when the column count is one.

Try changing `n - 1` to `n - 0` for a rejected rank, or to `n - 2` for a
replayed precondition violation on Tick(1). The latter occurs outside the
even starting value used by main. The eight-frame limit in this engine
applies to replay per function. Successful induction does not establish
runtime fuel or stack sufficiency. It leaves all compiled guards intact.

### Carry signed data through a countdown

The [signed countdown](variant-signed-countdown.spx) halves a nonnegative
counter and preserves a second i64, including negative values. With the
default rank, the second column can violate the nonnegativity rule. The
proof stays incomplete. Select the counter alone to prove termination and
ask whether the guarantee determines the whole answer.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --source "$D/variant-signed-countdown.spx" \
  --variant-induction --variant-rank-prefix 1 --unique-result clock.down
"$PYTHON" -IB "$D/verify_contracts.py" "$@" > "$TMPDIR/signed.json"
"$PYTHON" -IB "$D/verify_contracts.py" "$@" --verify "$TMPDIR/signed.json" --verdict
```

Supply `--variant-rank-prefix N` once with `--source` and
`--variant-induction`. Select 1 to 4 columns of the padded tuple
described above. A single parameter can supply multiple columns, so
width 2 selects both numbers of `Grid::Cell` even with the Boolean in
between. The row lists each contributing parameter index once. All
report forms record `variant_rank_prefix`. Changing or dropping the
selection invalidates a receipt, even if the same proof still succeeds.

The same width applies to both ends of every recursive edge. A short
tuple, negative selected value or stalled descent leaves the proof
incomplete. [Mutual recursion tests](test_variant_rank_prefix.py) check
both directions. The choice affects only the measure of progress.
Arguments, guarded calls, summaries and guarantees still include all
fields. For this option, postconditions use Z3's SMT tactic directly
under the existing limits. Unknown results stay incomplete.

[Replacing the data with zero](test_variant_signed_countdown.py) violates
the guarantee. The interpreter confirms the failure. The [measured
example](../../docs/AILANG-THIRTY-SIXTH-REVIEW.md#carrying-a-signed-value)
reports separate token counts for the receipt and its verified verdict.

## Bounded self-recursion with variant signatures

Use the [first example's commands](#a-checked-example) without
`--variant-induction` and with [variant-recursion.spx](variant-recursion.spx).
The `variant_recursion` engine checks `down` independently for `Idle` and
every admitted `Tick` payload. At seven, the guarded arm takes seven steps
before the zero case returns. This fits the limit of eight simultaneous
frames per function, including the first call. The full report records
this bound in `limits.frames_per_function`.

The checker expands calls in fresh binding environments, including each
frame's preconditions and postconditions. At the next self-call it still
checks the arguments, then marks the call unsafe to execute within the
bound. The placeholder result cannot establish safety even when discarded.
Guards, match arms and lazy operands preserve their execution conditions.
Proof requires that no admitted execution reaches this boundary.

Try these edits separately in a private copy.

- Changing `t <= 7` to `t <= 8` or `n - 1` to `n - 0` yields exit 4.
  Concrete evaluation reaches the limit. The `incomplete` body row records
  the input and `recursion limit`, without a fault trace. This leaves
  termination open. Other solver or expansion limits can also stop proof.
- Changing `n - 1` to `n - 2` yields exit 3. From three, the interpreter
  reaches one and then minus one, violating the nested precondition. The
  replay includes every frame and repeated call site. Only a concrete
  fault before the cutoff with a matching interpreter trace earns a
  refutation. When a body can fail, the checker tries a second query for
  an input that avoids expansion cutoffs in the selected branches. For
  example, if every positive Tick loops but Idle divides by zero, replay
  exposes the Idle fault. This preference cannot discharge an obligation.
  An inconclusive search or a cutoff before a later obligation can still
  leave other failures unexplored.

This profile accepts direct self-calls in bodies. It refuses mutual
cycles, calls in contracts and self-calls that pass every parameter
unchanged as its own argument. The latter is a syntactic check. A changed
argument expression alone gives no evidence of progress. The inventory
counts call sites toward the 128-obligation limit. Expanded trees are
limited to 32 simultaneous frames overall and 512 expressions per root.

## What the proof covers

- Acyclic modules use [bounded direct call expansion](CALL_PROOF.md).
  The checker expands argument evaluation, preconditions, body and
  postconditions. Concrete generic instances use the existing call profile.
- Recursive variant signatures use bounded expansion by default. Choose
  `--variant-induction` explicitly to request a proof by payload descent.
- Recursive modules with scalar signatures use
  [simultaneous induction](INDUCTION.md), including
  checks for strict descent and closure over each recursive group. A
  nondecreasing argument can block this proof without demonstrating
  nontermination. The checker selects its engine from the checked call
  graph before solving and never retries an inconclusive proof under a
  weaker rule.
- All engines use signed 64-bit bitvectors for `i64` and typed booleans.
  Division truncates toward zero and remainder follows the dividend's
  sign. Both operations check zero divisors and the minimum integer with
  divisor minus one. Only executed operands and branches need to be safe.
- With scalar signatures, the [local variant translation](variant_terms.py)
  handles ordinary Copy variants with `i64` or `bool` payloads. A
  constructor or nested conditional selects one leaf exactly once. Each
  field of that leaf is evaluated in order even if the match ignores it.
  Other leaves' payload expressions cannot execute. Each case tests the
  selected leaf against its own constructors. Arm bindings use checked
  field and local identities. A guard is reachable only after its pattern
  matches. Failed guards fall through in source order. The translator
  checks unguarded coverage independently and rejects missing cases.
- A direct scalar counterexample must reproduce on the original input and a
  fresh compiler-checked wrapper with a matching contract trace. Generic
  and recursive evidence follow their respective engine rules. Graph,
  source, compiler, solver library, Python bindings and review tools are
  bound into the full report.

## Check independent files together

Use `--batch` instead of `--source` for two to sixteen files. For example,
to prove the grid and the countdown and then replay the full receipt,
run these commands from the repository root with the environment above.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --variant-induction \
  --batch "$D/variant-grid.spx" "$D/variant-induction.spx"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" > "$TMPDIR/batch.json"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" --verify "$TMPDIR/batch.json" --compact --max-bytes 4096
```

The [graph batch](graph_batch.py) runs one live compiler command and
checks the order and digests before solving. Each module has separate
obligations. Nothing proved about one module becomes a premise for another.
The default selects the engine separately for each file. The explicit
`--variant-induction` option applies to **every** file in the list.
The first module uses the caller's solver. Each later module runs serially
in a fresh Python process so earlier queries cannot change the choice of
a witness. Replaying a concrete counterexample can invoke the compiler
again. No saved graph is accepted as input.

The full `semaprax.graph-contract-batch.v1` document has an ordered
`items` array. Put the shared `tools` field back into an item to reconstruct
its single-file report. The batch separately pins the graph batch driver
in `graph_batch`. In `semaprax.compact-graph-contract-batch.v1`, the outer
`full` digest covers the whole receipt. Each compact item's `full` covers
the corresponding reconstructed single-file receipt. Only the exact full
batch in the original order is accepted by `--verify`.

A refutation anywhere gives exit 3 even if another module remains
incomplete. Otherwise an incomplete row gives exit 4 and all proved
gives exit 0. Refusals give exit 2 with no partial output. These include
a malformed module, source or tool drift, a failed child process, or an
exceeded budget. Each source is limited to 1 MiB, the total to 8 MiB,
the encoded graph request to 10 MiB and its response to 32 MiB.
The 4 MiB full report limit and `--max-bytes` apply to the entire batch.
Each child has a 240-second deadline. Per-module solver limits are unchanged.

### Local comparison

[Three alternating pairs](contract-batch-local.json) at `eacbf088f` on arm64
macOS used the two inputs above, Z3 5.5.0 and the cached debug compiler at
`f3dd27c36`. The [driver](measure_contract_batch.py) checked that every
reconstructed item matched its separate report byte for byte, including
the selected witnesses. Run it with the same Python environment.

```sh
"$PYTHON" -I -B scripts/graph_review/measure_contract_batch.py --compiler "$SPX" --scratch "$TMPDIR"
```

| Cost for both proofs | Two commands | One batch |
| --- | ---: | ---: |
| Median elapsed time including startup | 915.465 ms | 805.131 ms |
| Full output bytes | 10,257 | 7,463 |
| o200k_base tokens | 4,282 | 2,870 |
| cl100k_base tokens | 4,225 | 2,823 |

Counts use tiktoken 0.12.0 `encode_ordinary` on complete UTF-8 reports
including final newlines. The separate column sums two independent
counts. The batch digest matched the timed receipt. This comparison
measures local verification overhead and response size for these two
files. It excludes prompts, model output and execution of compiled code.

## Limits and result handling

There are at most 32 callable/template rows and 128 obligations. Both
variant profiles admit up to 16 cases, 16 fields per case and 32 arms per
match. The local translation admits 16 constructor leaves per selection.
The existing scalar expression,
expansion, interpreter and solver limits also apply. The local variant
profile handles immutable aliases, constructor branches with no preliminary
statements, whole case patterns with named scalar bindings, wildcards,
guards and scalar match results. The signature profile accepts at most four
parameters with 64 total input slots per function, counting each scalar,
tag and field separately. It also handles forwarded values, variant-valued
branches and matches in preconditions and postconditions. This profile
refuses generic templates. Both profiles exclude
owned payloads, payloads other than `i64` and `bool`, generic or recursive
variant types, and grouped patterns with payload bindings.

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

## Request a small verdict

Use `--verdict` when deciding which proofs need inspection. Choose one
of `--verdict`, `--compact` or [`--explain`](#explain-a-failed-check).
Batches support the two JSON options. All run the same checks.
Only the complete report can be used with `--verify`.

For one source or a batch, `semaprax.graph-contract-verdict.v1` contains
the overall `status`, the full report digest in `full`, `authority` set to
`none` and `runtime_limits_proved` set to `false`. Each entry in `items`
follows input order and names the engine and status. It gives the counts
of functions and templates. The `unproved` list pairs each unresolved or
refuted ID with its status, functions first and then templates in report
order. Open the full report for witnesses or individual obligations.

To compare the three responses, run the following in a private scratch
directory with fresh output paths. Each replay must match the saved full
report byte for byte before the checker writes its answer.

```sh
D=scripts/graph_review
set -- --compiler "$SPX" --scratch "$TMPDIR" --variant-induction \
  --batch "$D/variant-grid.spx" "$D/variant-induction.spx"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" > "$TMPDIR/full.json"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" --verify "$TMPDIR/full.json" \
  --compact > "$TMPDIR/compact.json"
"$PYTHON" -I -B "$D/verify_contracts.py" "$@" --verify "$TMPDIR/full.json" \
  --verdict --max-bytes 512 > "$TMPDIR/verdict.json"
```

| Two variant proofs on 30 December 2026 | Full | Compact | Verdict |
| --- | ---: | ---: | ---: |
| Bytes | 7,463 | 2,103 | 388 |
| o200k_base tokens | 2,873 | 667 | 120 |
| cl100k_base tokens | 2,835 | 653 | 120 |

On the same arm64 Mac with the cached compiler at `f3dd27c36` and
Z3 5.5.0, both projections identified the full report by SHA-256
`a0500495ae826afd03639930e3ca3294bdb2c7ef0f3a9e28ca7c42a6f3dce948`.
The counts use tiktoken 0.12.0 `encode_ordinary` on each complete UTF-8
response including the final newline. They exclude prompts, model output
and any separately retrieved evidence. The verdict saved 95.8% of the
full response tokens for these inputs. It does not reduce solver work.
Unproved rows take additional space. A response exceeding the budget is
refused in full.

This optional checker trusts the compiler graph, symbolic translation
and Z3. It supplies no production certificate and proves no finite runtime
fuel or stack budget. The compiler's [Bounded SMT Discharge v1](../../docs/SMT-DISCHARGE-V1.md)
and assurance manifest retain their original linear-arithmetic admission
rules. Neither execution guards nor source files change.
