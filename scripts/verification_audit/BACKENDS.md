# Concrete backend comparison v1

Use `backends.py` for a trusted standalone source with a persistent
`app.main` named `main`, no parameters, a signed 64-bit result and at least
one postcondition. It admits the complete audited scalar graph profile and
a pure persistent call tree. It runs the checked interpreter, builds the
ordinary native executable and the Core Wasm package, and invokes each
target once. Only explicitly selected trusted programs should be executed.
This is a local execution tool with the operator's permissions.

```sh
python3 -I -B scripts/verification_audit/backends.py \
  --compiler "$SPX" --source "$SOURCE" --scratch "$SSD_SCRATCH" \
  --clang "$CLANG" --node "$NODE" --strict
```

Supply absolute paths and an existing scratch directory. The private
directory holds an exact snapshot and the build outputs. The native driver
finds the supplied Clang via a private search path. The Wasm runner checks
the module's import list before instantiation. The report binds source,
graph, selected binaries, runner and observed executable artifacts to SHA-256
digests. Tool and source bytes are reread, and artifacts are checked before
and after execution. Keep the filesystem stable and trusted. These checks
cannot detect substitution followed by restoration. Compiler drivers can
invoke a system toolchain. The report does not identify every transitive
library, SDK, interpreter or linker, and binary digests can vary by build.

`semaprax.concrete-backends.v1` compares exact canonical signed return
values or the failing contract phase. It does not assert a matching failing
frame, trace, full-program equivalence or a proof. Missing tools, refused
builds, malformed results, timeouts, other failures and unsupported graphs
remain incomplete. Standard output contains one JSON report after a valid
audit. Input or binding refusal exits 2. Disagreement always exits 1.
`--strict` also exits 1 for an incomplete run or an agreed contract
failure. Only `agreed_return` passes strict mode. Without strict mode, a
report can describe incomplete execution or an agreed failure with exit 0.

The focused `test_backends.py` suite runs the three real backends when
`SPX`, `CLANG` and `NODE` are all supplied. Use an SSD `TMPDIR`.

## Replay a proved input on all three targets

Use [the narrow example](../graph_review/VERIFY-CONTRACTS.md#check-proofs-against-the-interpreter)
and the full receipt from the installed compiler. Set `SOURCE` to the
absolute path of that same file. Use absolute paths to a trusted compiler,
Clang, Node, Python with Z3, and an existing private scratch directory.

```sh
"$SPX" verify --contracts "$SOURCE" --solver "$PYTHON" --scratch "$TMPDIR" \
    --exercise --strict-coverage --full > "$TMPDIR/exercise.json"
"$PYTHON" -IB scripts/verification_audit/exercise_backends.py \
    --compiler "$SPX" --solver "$PYTHON" --scratch "$TMPDIR" \
    --source "$SOURCE" --receipt "$TMPDIR/exercise.json" \
    --function exercise.narrow --case 0 --clang "$CLANG" --node "$NODE" --execute
```

The example selects the only valid input, `123456789`, from the solver.
Case indices start at zero within the selected function. Supply a full
successful exercise receipt and a function whose exercise passed. A missing
case, unsupported project or changed receipt is refused. The
command requires `--execute` because the tools and resulting programs run
with the operator's permissions. Use only trusted inputs on a stable host.

For a seeded exercise, specify `--exercise-seed N` when creating the
receipt. The audit reuses the recorded seed during replay. Choose a case
whose `origin` is `seeded` to check a generated input on all three targets.

For recursive records, create the full receipt with the same ordered
`--record-rank FUNCTION_ID FIELD_ID` selections as the proof. For guarded
variant induction, use `--variant-induction` when creating the receipt.
The audit recovers those options and requires byte-exact compiler replay.
For example, use [record-mutual.spx](../graph_review/record-mutual.spx)
with `--record-rank walk.left walk.remaining --record-rank walk.right walk.remaining`
and select `--function walk.left --case 1` from a six-case exercise.

Before exposing a private entry, the audit recompiles the selected case
helper and checks the original graph and sole call. It checks ordered
field IDs, ownership modes, types and literals for flat records. For
optional fields it checks the exact constructor and payload ID, and for
text it checks the decoded string including any embedded NUL. For
Copy variants it rebuilds the exact helper from the graph, including tag
and active payload comparisons. A variant result keeps its typed expected
value. Each backend returns 1 for an exact match and 0 for a disagreement.
The report binds the case helper separately from the executable entry.
This exercises the compiled comparison, without exporting a variant ABI.

For tuple results, the audit reconstructs the helper from the original
source, typed inputs and ordered result fields. It verifies one staged
call, the binding used by every projection and the exact comparison order.
Each target returns 1 only when all fields match. Float fields distinguish
the two zeros and compare NaN by class, not payload. The report retains the
tuple prediction. This checks one selected case through a scalar entry.

For record modules with text fields, use Node with `--permission` support
(tested with Node 24). The [text runner](wasm_text_runner.mjs) uses
`instantiateBytes` from the trusted compiler's generated `semaprax.js`.
The driver binds the module and loader digests, restricts Node file reads
to the runner and these two files, and checks for drift before releasing
the observation. The runner checks the actual bytes and rejects imports
outside its scalar, byte and string list before loading any generated
code. The loader also checks its embedded module digest. The audit
records the loader digest in `lanes.wasm.runtime`. A status of
`unadmitted_imports` means the execution was incomplete.

This requires a trusted compiler, generated runtime and local tools. The
Node permission flags do not make untrusted JavaScript safe to run. The
separate scalar benchmark runner keeps its original import restrictions.

For a locked scalar entry, set `SOURCE` to the absolute path of its
`semaprax.toml` and create the exercise receipt from that same project.
Choose `--function` from `project.instances[].id` for a concrete generic
execution, or use an ordinary function ID. The output includes the full
project binding. The tool replays the exact receipt against the project
before selecting a case, then checks the authenticated source projection
and project binding before and after the runs. It assumes a trusted, stable
workspace. Report and tool output can disclose source and witness values on
stdout. This workflow grants no ambient network authority.

The compiler first regenerates the receipt byte for byte, including its
original interpreter executions. The tool builds a private entry function
from the selected identifier, parameter types and scalar literals. When
there is an existing entry it must have one unambiguous `fn main(`
declaration. The private copy renames it and the checked graph must retain
every original node with only that name changed. Ambiguous source text or
a call that would change target stops the run. The tool checks the generated
call, including the argument order and the conversion of true to 1 and
false to 0. It then interprets the wrapper and runs the native and Core
Wasm builds in sequence. It never writes to the original source.

A `semaprax.exercise-backends.v1` report records the predicted typed value,
normalized integer, observed results and digests for the proof, input,
wrapper, graphs, interpreter, tools and available artifacts. A difference
from the model is a disagreement even when all backends agree with one
another. Exit 0 requires all three returns to match the model. Exit 1
reports a disagreement or incomplete run. Check each lane for a refused
build, missing tool, timeout, trap, malformed response or process failure.
Exit 2 indicates input, replay or binding refusal. Each external command
has a deadline. The result covers the selected execution only.

A refused build reports the stage, tool role and a fixed recovery hint.
Compiler output is represented by digests. The driver never substitutes
a different tool. On macOS, `--clang /usr/bin/clang` passed the structured
replay checks. A direct Command Line Tools binary refused those builds on
the same host. The cause was not isolated.

[Focused controls](test_exercise_backends.py) cover the solver input,
a Boolean result, an edited wrapper, drift, unavailable cases, artifact
binding and simulated discrepancies. The same toolchain and filesystem
assumptions as the standalone comparison apply.
