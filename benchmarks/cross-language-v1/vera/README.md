# Vera contract evolution trial

[Review and results](../../../docs/VERA-REVIEW.md) · [Local capture](local.json) · [Second capture](replay.json) · [Startup comparison](STARTUP.md) · [Parallel startup and native replay](PARALLEL.md)

This opt-in experiment compares a body verifier with a revision comparison
and sampled interpreter trials. These tools answer different questions.
This is outside the official runnable comparison set and has no aggregate
language score.

## Sparse edits across line shifts

The [anchored packet trial](anchored_trial.py) reuses the eight-function
SEMAPRAX module from the incremental study. It compares old and new packets
against the same baseline. The [results](../../../docs/COMPARISON-FIFTEENTH-FOLLOW-UP.md)
include both tokenizer counts and proof decisions. No Vera installation
or model access is needed for this follow-up.

With the trusted absolute compiler path, Python environment with Z3 and
the pinned local tokenizer cache, and a private absolute scratch directory,
run from the repository root.

```sh
D=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$D/anchored_trial.py" --compiler "$SPX" \
  --scratch "$SCRATCH" --verify "$D/anchored.json"
```

Omit `--verify` to generate a receipt for a different compiler build.
The [recorded result](anchored.json) binds the tool identities and source
and packet hashes. Verification reruns the checks before comparing bytes.

## Inputs and trust

The two languages use a one-argument identity function. The three edits
return zero, return zero after replacing the postcondition with true, or
return zero only for an admitted input of zero. SEMAPRAX also needs a
stable module entry point. Its unchanged `main` promises zero and returns
zero. Source sizes include the entire file. Vera `Int` and SEMAPRAX
`i64` have different arithmetic semantics in general. These fixtures
use equality and small constants, without arithmetic.

The local installation used CPython 3.13.13 and the
[official Vera v0.2.11 wheel](https://github.com/aallan/vera/releases/tag/v0.2.11)
with SHA-256 `a10e553cf3ff36a32b47551eedd6c4ed892c07a6122e671ccc0b55f2a861e608`.
Install the verified wheel into a dedicated environment with `lark==1.3.1`,
`z3-solver==5.5.0.0`, `wasmtime==51.0.0` and `tiktoken==0.12.0`. Prepare both
tokenizer vocabularies before running offline. The captures record the Vera
code and metadata hashes, dependency versions and exact compiler and adapter
hashes. The SEMAPRAX compiler includes the
[callback fix](https://github.com/wavect/semaprax/commit/f7ea1a9e0de391579326bc0d359e802043252c6e).
The local Cargo test profile used one build worker, no incremental
compilation or debug info, and 512 codegen units for `semaprax`. Compiler
digests affect the tokenization of responses even when verdicts agree.

## Run locally

Supply the environment's Python, trusted compiler and an existing empty
scratch directory as absolute paths. Execute these separately in an OS
sandbox denying network and user home reads, with writes limited to the
private scratch area. The Python driver does not install an OS sandbox.
Use private SSD paths for scratch, `TMPDIR` and the tokenizer cache.

```sh
D=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/first.json"
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/second.json"
"$PYTHON" -I -B -m unittest discover -s "$D"
```

Each capture runs two passes of Vera's installed `vera.cli:main` and
SEMAPRAX's [against.py](../../../scripts/graph_review/AGAINST.md). It checks
the verifier's structured counts, obligations and error codes, probes
`verify --against` with both files present, validates the SEMAPRAX witness
and compact receipt binding, then compares observations across passes.
It charges the first pass's exact source and JSON response bytes under
`cl100k_base` and `o200k_base`. The report excludes process startup,
CLI arguments, internal compiler traffic and prompt framing.

Finally [break_body.py](../../../scripts/graph_review/BREAK_BODY.md) starts
from a body returning the parameter under each of two contracts. It checks
each body-only candidate and samples the accepted ones on 0 and 2. The
constant-zero candidate digest must match the corresponding earlier fixture.
The captures include every disposition, the cases and the full receipt
digests. A refused candidate contributes no observed behavior.

## Static body trial

[Study and interpretation](../../../docs/VERA-BODY-REVIEW.md) · [Capture](body-local.json) · [Replay](body-replay.json)

Use the same isolated environment, release wheel, tokenizer cache, trusted
compiler and sandbox described above. The [body checker](../../../scripts/graph_review/BODY_PROOF.md)
uses the same environment's Z3 package. Give each invocation its own
temporary subdirectory under a private writable scratch directory.

```sh
D=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$D/body_trial.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/body-1.json"
"$PYTHON" -I -B "$D/body_trial.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/body-2.json"
cmp "$SSD_TMP/body-1.json" "$SSD_TMP/body-2.json"
"$PYTHON" -I -B -m unittest discover -s "$D" -p test_body_trial.py
```

Each capture runs two passes of the six matched programs and one
SEMAPRAX-only overflow probe. The four original candidates also run
with the SEMAPRAX identity baseline. The driver validates every expected
clause and status, concrete counterexample arguments, receipt binding,
the compact row projection and combined repair decisions. It requires
the same normalized Vera outcomes and identical SEMAPRAX JSON across
passes. It records costs for the first pass only. Source bytes are
generated by `fixtures` in [body_trial.py](body_trial.py) and
[measure.py](measure.py). Tool versions, binary hashes and selected
witnesses can change across hosts.

## Call trial

[Study and upstream references](../../../docs/VERA-CALL-REVIEW.md) ·
[Command and schema](../../../scripts/graph_review/CALL_PROOF.md) ·
[Fixtures](calls)

Use the same pinned environment and sandbox as above. `call_trial.py`
invokes released Vera and the new local command on four matched programs.
Three additional SEMAPRAX controls test specialization and empty domains.
Each invocation runs the matrix twice. It validates semantic Vera output,
checks each SEMAPRAX receipt against a second compact invocation, decodes
the function references and verifies the expected phases, failures and
template membership. It records exact byte and token costs including
formatting and trailing newlines. Run sequentially.

```sh
D=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$D/call_trial.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/calls-a.json"
"$PYTHON" -I -B "$D/call_trial.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/calls-b.json"
cmp "$SSD_TMP/calls-a.json" "$SSD_TMP/calls-b.json"
```

Compare [the first capture](call-local.json) with [the second](call-replay.json).
A different trusted compiler, solver build, Python runtime or study driver
will change the hashes. Only the local pair is expected to match exactly.

Run the production [backend audit](../../../scripts/verification_audit/BACKENDS.md)
separately on a trusted host. Supply absolute compiler, Clang and Node
paths and a private scratch directory. This step compiles and executes
two fixed, reviewed SEMAPRAX fixtures. It does not import Vera.

```sh
"$PYTHON" -I -B "$D/call_backends.py" --compiler "$SPX" --scratch "$SSD_TMP" \
  --clang "$CLANG" --node "$NODE" --strict > "$SSD_TMP/call-backends.json"
```

The [local backend receipt](call-backends.json) records per-lane outcomes
and digests. Native binaries can differ across builds. The runner requires
all three lanes, an agreed return of 1 in `good` and a requirement failure
in `bad_argument`. A missing observation fails the control.

## Recursive trial

[Analysis](../../../docs/VERA-INDUCTION-REVIEW.md) ·
[Proof and repair commands](../../../scripts/graph_review/INDUCTION.md) ·
[Programs](recursion) · [Capture](induction-local.json) ·
[Repeat](induction-replay.json) · [Controls](induction-controls.json)

Reuse the pinned private Python environment, tokenizer cache and OS
sandbox described above. Run each command separately from the repository
root. All programs and the compiler are explicit inputs. The trial uses
the released Vera verifier on five programs. It also executes `score` in
the two successful fixtures, `good` and `reset`. Only `verify --json`
responses contribute to Vera's measured verification costs. No execution
of the stuck recursion is requested. The SEMAPRAX side invokes full and
compact induction independently on nine checked programs. Two passes run
inside each capture. The trial checks obligation order, group membership,
selected frame paths and status, including inconclusive measures.

```sh
D=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$D/induction_trial.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/first-recursion.json"
"$PYTHON" -I -B "$D/induction_trial.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/second-recursion.json"
cmp "$SSD_TMP/first-recursion.json" "$SSD_TMP/second-recursion.json"
```

Run the separate production control only on a trusted host with absolute
paths to the selected tools. It invokes the existing backend audit on
`good`, `bad_base` and `reset` and separately interprets `lib.down` on
3 and 300. It checks executable and source identities, all three lanes,
the expected contract failure and the interpreter's depth outcome.
The command executes local programs and does not import Vera.

```sh
"$PYTHON" -I -B "$D/induction_controls.py" --compiler "$SPX" --scratch "$SSD_TMP" \
  --clang "$CLANG" --node "$NODE" --strict > "$SSD_TMP/recursion-controls.json"
```

To exercise the repair decisions, set `SPX` in the environment and run the
[focused live test](../../../scripts/graph_review/test_recursive_repair.py)
using the same Python environment.

```sh
SPX="$SPX" "$PYTHON" -I -B -m unittest discover -s scripts/graph_review -p test_recursive_repair.py -v
```

## Speculative edits and generated trials

[Analysis](../../../docs/VERA-EDIT-REVIEW.md) · [Local capture](edit-local.json)

Use the trusted private Python 3.13 environment and token cache above.
The comparison additionally uses `lsprotocol==2025.0.0` and its installed
dependencies. A separate trusted directory containing those packages can
be passed with `--lsp-dir`. Set `SCRATCH` to a private absolute directory.
From the repository root, run the following separately.

```sh
study=benchmarks/cross-language-v1/vera/edit_trial.py
"$PYTHON" -I -B "$study" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/edits.json"
"$PYTHON" -I -B "$study" --compiler "$SPX" --scratch "$SCRATCH" \
  --verify "$SCRATCH/edits.json" > "$SCRATCH/edits-again.json"
cmp "$SCRATCH/edits.json" "$SCRATCH/edits-again.json"
```

The driver calls the release's `speculative_edit` function in a fresh
verification session for each pair. The baseline uses the same path as
the edited buffer. Each SEMAPRAX compact response comes from a second
invocation with full receipt verification. The driver also runs
`vera test --json --distrust --trials 6` and `proof_trials.py` for the
four original source variants. The requested count is a generator setting.
Read actual trial counts in the result. The programs are compiler and
interpreter inputs. Use only a trusted checkout and dependencies.
This driver adds no installation, network lookup or sandbox of its own.

### Compare source transport

[Transport evidence](edit-transport.json) uses the captured toolchain
and [single replacement format](../../../scripts/graph_review/PREVIEW.md#preview-a-replacement-against-a-cached-baseline).
Run `edit_transport.py --compiler "$SPX" --scratch "$SCRATCH"` in the same
Python environment. Supply `--verify` with the first output to check a
second run. The adapter verifies its reconstructed source for both
languages. For SEMAPRAX it runs a fresh packet preview and checks
the exact original compact response. Vera costs reuse the response
to the identical full candidate. This models a transport outside Vera.
The Vera server does not have to understand the packet.

## Repeated edits, effect proposals and the editor

[Study](../../../docs/VERA-SESSION-REVIEW.md) ·
[Session measurements](session-local.json) · [Caller and compiler observations](effect-local.json) ·
[Development host](editor-local.json)

Use the same pinned environment, tokenizer cache, local compiler and private
scratch as the speculative edit trial. `LSP_DIR` is the absolute trusted
directory for the extra LSP packages. Omit `--lsp-dir "$LSP_DIR"` when the
environment already includes them. Run each command separately.

```sh
base=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$base/session_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" > "$SCRATCH/session.json"
"$PYTHON" -I -B "$base/session_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" --verify "$SCRATCH/session.json" > "$SCRATCH/session-repeat.json"
"$PYTHON" -I -B "$base/effect_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" > "$SCRATCH/effects.json"
"$PYTHON" -I -B "$base/effect_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" --verify "$SCRATCH/effects.json" > "$SCRATCH/effects-repeat.json"
```

Session replay checks input and tool hashes, snapshot counts, results,
exits and token costs. It excludes elapsed time and Vera cache counters.
The effect replay checks every byte. It calls Vera's local row-selection
and rewrite functions and verifies hypothetical text without an LSP client.
SEMAPRAX receives each controlled edit through `check --json`.

For the host trial set `CODE` to an absolute VS Code application executable
and `SHORT_SCRATCH` to a short private directory on the SSD so macOS can
create its IPC sockets. The launcher creates a disposable profile with
workspace trust prompts disabled for the generated fixture and a mock
keychain. It opens a separate development window. Do not select your usual
profile. The driver requires no npm packages or network installation.

```sh
"$PYTHON" -I -B "$base/editor_host.py" --code "$CODE" --compiler "$SPX" \
  --python "$PYTHON" --scratch "$SHORT_SCRATCH"
```

The Node process tests use `SPX` and `SPX_PYTHON` to select live tools.
From the repository root, run `node --test --test-concurrency=1` with
`editors/vscode/test/proof-preview.test.js` or
`editors/vscode/test/proof-process.test.js`. For Python controls use
`"$PYTHON" -I -B -m unittest discover -s scripts/graph_review -p test_preview_session.py`.
Select `test_buffer_preview.py` and `test_effect_frontier.py` separately.
Export `SPX` and a private `TMPDIR` to enable the live cases.

## Incremental verification and the private worker

[Analysis](../../../docs/VERA-INCREMENTAL-REVIEW.md) ·
[Incremental capture](incremental-local.json) · [Replay](incremental-replay.json) ·
[Token costs](incremental-costs.json) · [Worker capture](worker-local.json) ·
[Worker replay](worker-replay.json) · [Editor comparison](worker-host.json)

Use the pinned Python dependencies, trusted absolute compiler path, offline
tokenizer cache and private scratch directory described above. Set `TMPDIR`
to private scratch before starting the process. Use a short private path
for `SHORT_SCRATCH` on macOS. Run each command separately from the repository
root. Set `LSP_DIR` to the extra trusted LSP dependency directory, or omit
that option if those dependencies are installed in the environment.

```sh
base=benchmarks/cross-language-v1/vera
export TMPDIR="$SCRATCH"
"$PYTHON" -I -B "$base/incremental_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" > "$SCRATCH/incremental.json"
"$PYTHON" -I -B "$base/incremental_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" --verify "$SCRATCH/incremental.json" > "$SCRATCH/repeat.json"
"$PYTHON" -I -B "$base/incremental_costs.py" "$SCRATCH/incremental.json" "$SCRATCH/repeat.json"
"$PYTHON" -I -B "$base/worker_trial.py" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/worker.json"
"$PYTHON" -I -B "$base/worker_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --verify "$SCRATCH/worker.json" > "$SCRATCH/worker-repeat.json"
"$PYTHON" -I -B "$base/editor_host.py" --compare-reuse --code "$CODE" \
  --compiler "$SPX" --python "$PYTHON" --scratch "$SHORT_SCRATCH"
```

`incremental_trial.py` verifies each edit against an independently initialized
oracle in each language. Within SEMAPRAX, it compares baseline-only and
incremental previews using the same body engine and identical artifacts.
Counters include initialization. Graph calls include interpreter replay
wrappers. The scoped compiler hash timer measures Python `file_digest` time
on the selected executable. The measurements include instrumentation cost.
`incremental_costs.py` counts the two serialized reply shapes after checking
the captures agree apart from timing. `--verify` on this cost script expects
an exact cost capture with the same input file digests.

`worker_trial.py` times separate Python processes versus one worker from
launch through shutdown. It requires the same inner response bytes for
every edit. Its binary frame lengths and response byte counts measure
transport. The two trial drivers ignore nanosecond timing fields during
replay and compare the remaining fields exactly.

The development host comparison runs two disposable VS Code profiles
sequentially and checks the hashes of the displayed reports, request and
worker counts, disk state, dirty buffers and scratch cleanup. The focused
worker test uses `SPX`, `SPX_PYTHON` and `TMPDIR` with
`node --test --test-concurrency=1 editors/vscode/test/proof-worker.test.js`.

Proof reports bind tool source hashes. To reproduce an older capture with
its original hashes, use its original revision. The [preceding study](../../../docs/VERA-SESSION-REVIEW.md)
was recorded at [232bf3b1c](https://github.com/wavect/semaprax/commit/232bf3b1c).
Do not replace an older capture's tool bindings with those from a new checkout.

### Compare the packed replies

[Packed costs](packed-local.json) cover the five multi-function edits above
and the earlier seven single-function edits. The trial uses the saved
captures and pinned tokenizers. It checks every compact reply survives
[packing and unpacking](../../../scripts/graph_review/PREVIEW.md#pack-a-compact-reply-for-an-agent)
byte for byte and also reports totals excluding the blank-line case.

```sh
base=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$base/packed_trial.py" > "$SCRATCH/packed.json"
"$PYTHON" -I -B "$base/packed_trial.py" --verify "$SCRATCH/packed.json"
```

This is offline response accounting. Tool definitions, prompts, protocol
instructions and incoming edits are excluded. The process benchmark uses
the original compact response envelope. It does not send packed frames.

## Behavior, comparison work and replay traffic

[Study](../../../docs/VERA-BEHAVIOR-REVIEW.md) · [Paired trial](behavior-local.json) ·
[Repeat](behavior-replay.json) · [Reply costs](behavior-costs.json) ·
[Conversation](behavior-conversation.json)

Use the same pinned environment and absolute paths as for the incremental
trial above. Run the following separately in private scratch.

```sh
base=benchmarks/cross-language-v1/vera
export TMPDIR="$SCRATCH"
"$PYTHON" -I -B "$base/incremental_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" > "$SCRATCH/local.json"
"$PYTHON" -I -B "$base/incremental_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" --verify "$SCRATCH/local.json" > "$SCRATCH/replay.json"
"$PYTHON" -I -B "$base/incremental_costs.py" "$SCRATCH/local.json" "$SCRATCH/replay.json"
"$PYTHON" -I -B "$base/conversation_trial.py" > "$SCRATCH/cost.json"
cmp "$SCRATCH/cost.json" "$base/behavior-conversation.json"
```

The updated trial distinguishes attempted queries from solver calls and
counts full contract row evaluations. Both modes use the current prover.
The archived `incremental-*.json` measurements used the earlier engine.
Each complete trial measures only its own pinned configuration. Tool digests
and response costs may change with a different compiler or prover.

The conversation model reuses the [seven-edit capture](edit-local.json).
It checks the archive pin, source costs, response digests and round trips
under the pinned tokenizers. It measures setup using either the complete
guides or the [agent reference](../../../scripts/graph_review/AGENT_TRANSPORT.md).
It does not run the compiler. The separate [live CLI test](../../../scripts/graph_review/test_local_replay.py)
checks the two distant insertions, local report verification, packed output,
budget refusal and stale evidence against an absolute `SPX`.

To audit packed responses on the updated pair, run this from the Vera
benchmark directory. Use the same Python environment with pinned
tokenizers. The helper also checks reconstruction of the compact bytes.

```sh
"$PYTHON" -B - <<'PY'
from pathlib import Path
import packed_trial as p
pair = [Path(f"behavior-{name}.json") for name in ("local", "replay")]
cost = p.incremental_costs.calculate(pair)
assert p.edit.wire(cost) == Path("behavior-costs.json").read_bytes()
result = p.multi_study(p.m.k.TokenCounter(), p.m.decode(pair[0].read_bytes()), cost)
print(result["totals"], result["excluding_spacing"])
PY
```

## Diagnostic and module trials

[Findings and scope](../../../docs/VERA-DIAGNOSTIC-REVIEW.md) ·
[Premises](diagnostic-premise.json) · [Repairs](diagnostic-repair.json) ·
[Structure](diagnostic-shape.json) · [Session work](diagnostic-session.json)

Use the Python environment, offline token cache and LSP dependencies above.
Run from the repository root with `PYTHON` and `SPX` pointing at trusted
absolute executables. Use a fresh private absolute `SCRATCH` on the project
volume, set `TMPDIR` to that directory, and set `LSP_DIR` to the directory of
extra LSP dependencies. The comparison executes Python from both revisions.
Inspect both before using the benchmark. Run one command at a time.

```sh
bench=benchmarks/cross-language-v1/vera
export TMPDIR="$SCRATCH"
"$PYTHON" -I -B scripts/graph_review/repair_census.py --compiler "$SPX" > "$SCRATCH/repair.json"
"$PYTHON" -I -B scripts/graph_review/repair_census.py --compiler "$SPX" --verify "$SCRATCH/repair.json"
"$PYTHON" -I -B "$bench/premise_trial.py" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/premise.json"
"$PYTHON" -I -B "$bench/premise_trial.py" --compiler "$SPX" --scratch "$SCRATCH" --verify "$SCRATCH/premise.json"
"$PYTHON" -I -B "$bench/shape_trial.py" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/shape.json"
"$PYTHON" -I -B "$bench/shape_trial.py" --compiler "$SPX" --scratch "$SCRATCH" --verify "$SCRATCH/shape.json"
mkdir "$SCRATCH/prior"
git archive 62320f3eebadf5b9cf11b2a0ea83284a67cc5213 scripts/graph_review | tar -x -C "$SCRATCH/prior"
"$PYTHON" -I -B "$bench/session_work.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --prior-dir "$SCRATCH/prior/scripts/graph_review" --lsp-dir "$LSP_DIR" \
  --repeat 2 > "$SCRATCH/session.json"
```

The first three trials replay complete local captures. Different tool
bytes, including a different compiler build, can change the output.
The session trial times two uninstrumented runs per revision and uses a
separate instrumented pass. Check `pins` before comparing two runs.
Wall times vary. It verifies against cold outputs on each revision and
compares across revisions after substituting the four changed tool hashes
within tool identities. The LSP reference uses the released Vera package.

## Alternative edits, interacting conflicts and integer boundaries

Use the trusted Python, compiler, private scratch and extra LSP directory
described in [diagnostic trials](#diagnostic-and-module-trials). Prepare
the two pinned token encodings offline. Run these focused commands
separately from the root with `TMPDIR` set to the same scratch directory.

```sh
bench=benchmarks/cross-language-v1/vera
measure_alternatives() {
  driver="$bench/${1}_trial.py"
  shift
  "$PYTHON" -I -B "$driver" --compiler "$SPX" --scratch "$SCRATCH" "$@"
}
measure_alternatives conflict > "$SCRATCH/conflict.json"
measure_alternatives conflict --verify "$SCRATCH/conflict.json"
measure_alternatives overflow > "$SCRATCH/overflow.json"
measure_alternatives overflow --verify "$SCRATCH/overflow.json"
measure_alternatives batch --lsp-dir "$LSP_DIR" > "$SCRATCH/batch.json"
```

The first two drivers check full local receipt equality on replay. The
timing capture varies by design. Each workload in `batch_trial.py` starts
with seven fresh cold decisions. Four new sessions then measure the two
orders, sequential then batched and batched then sequential. A separate
instrumented session per mode counts calls. Every SEMAPRAX reply is checked
byte for byte against cold generation. Two Vera sessions each compare every
reply with a separately initialized verification session.

Elapsed preview times include packet construction and generation of individual
replies. They exclude initialization, cold oracles, instrumentation, aggregate
serialization, token counting, process launch, transport and editor UI.
The repeated workload matches the earlier seven edits. The distinct workload
keeps the unchanged input once and replaces the final three repeats with
different whitespace changes. These are tiny alternatives to one baseline,
not seven cumulative edits. See the [study](../../../docs/VERA-ALTERNATIVES-REVIEW.md)
for workload-specific comparisons and evidence limits.

## Compiler reuse, behavior checks and trial coverage

Use the trusted Python, compiler, extra LSP packages, private absolute scratch
directory and prepopulated tokenizer caches described [above](#inputs-and-trust).
The compiler must include [graph batch v1](../../../docs/GRAPH-BATCH-V1.md).
Run from the root, with one command at a time.

```sh
export TMPDIR="$SCRATCH"
run_comparison() {
  driver="benchmarks/cross-language-v1/vera/${1}_trial.py"
  shift
  "$PYTHON" -I -B "$driver" --compiler "$SPX" --scratch "$SCRATCH" "$@"
}
run_comparison grouped --lsp-dir "$LSP_DIR" > "$SCRATCH/grouped.json"
run_comparison fixed > "$SCRATCH/fixed.json"
run_comparison fixed --verify "$SCRATCH/fixed.json"
run_comparison pair > "$SCRATCH/pair.json"
run_comparison pair --verify "$SCRATCH/pair.json"
```

- [Grouped graph execution](grouped_trial.py) repeats the previous two
  seven-proposal workloads. Each mode uses a new incremental session per run.
  Time the two modes in alternating order and instrument them separately.
  Each result must match independently regenerated proof bytes. The Vera
  reference checks its own answers against fresh verification sessions.
  Wall times vary and are excluded from exact replay requirements.
- [Fixed contracts](fixed_trial.py) compares an equivalent rewrite, a
  change under a weak guarantee and a deliberately weakened guarantee.
  The SEMAPRAX commands regenerate the full receipts before returning
  compact answers. The comparison records hashes and token counts on the
  pinned encodings. The Vera projection excludes variable timing.
- [Pair coverage](pair_trial.py) records arguments and outcomes from the
  installed Vera Wasm trial runner with distrust mode enabled. Only this
  experiment wraps the private runner. Changes to Vera's private API can
  require updating the driver. SEMAPRAX independently checks the finite
  Boolean target set and compares the recorded interpreter inputs to each
  target. Repeat receipts require exact tool and source identities.

See the [study](../../../docs/VERA-COVERAGE-REVIEW.md) for results and
limitations of each comparison.

### Isolated graph measurements

The [recorded grouped run](coverage-grouped.json) used a smaller Unix
[comparison harness](isolated_graph.rs). The full CLI build stopped under
memory pressure. The harness compiles the new graph module directly, uses
the same cached library for ordinary and grouped graphs, and executes the
previously built interpreter for runtime checks. The version here uses
a relative module path and Rust formatting. Its file hash will differ
from a scratch build. The interpreter and library are trusted local inputs.
The [identity record](coverage-isolation.json) includes the three binary
digests and the new module's digest. The library digest identifies the
file selected for the trial. A digest alone cannot prove the link step.

To repeat this profile, set `DEPS` to the private build's dependency
directory and `LIB`, `SERDE`, `JSON` and `SHA` to absolute paths of the
matching SEMAPRAX, serde, serde_json and sha2 rlibs. Set `SPX` to the
trusted reference CLI with contract trace support. Use matching rustc
and dependency versions. The harness embeds this interpreter path.

```sh
v=benchmarks/cross-language-v1/vera
SPX="$SPX" rustc --edition=2021 -Cdebuginfo=0 -L "dependency=$DEPS" \
  --extern "semaprax=$LIB" --extern "serde=$SERDE" \
  --extern "serde_json=$JSON" --extern "sha2=$SHA" \
  "$v/isolated_graph.rs" -o "$SCRATCH/graphs"
"$PYTHON" -I -B "$v/compare_graphs.py" --runtime "$SPX" \
  --graph-adapter "$SCRATCH/graphs" --library "$LIB" > "$SCRATCH/isolation.json"
SPX="$SCRATCH/graphs" run_comparison grouped --lsp-dir "$LSP_DIR" > "$SCRATCH/grouped.json"
```

[Cross-checking](compare_graphs.py) must succeed for every ordered graph
before interpreting timings. It checks these specific inputs only.
The fixed and pair measurements use the reference CLI directly.

## Trial generation and review reuse

The [study](../../../docs/VERA-GENERATION-REVIEW.md) compares first-16 and
complete Vera executions, three SEMAPRAX strategies and three integer
inventories. Use the same trusted Python, private scratch and populated
tokenizer cache as [above](#inputs-and-trust). Set `SPX` to a trusted CLI
and `GRAPH_CLI` to a CLI with grouped graph support. The recorded review
timings use the rebuilt [isolated harness](#isolated-graph-measurements).
Run each command from the root, one at a time.

```sh
export TMPDIR="$SCRATCH"
v=benchmarks/cross-language-v1/vera
for trial in integer palette
do
  "$PYTHON" -I -B "$v/${trial}_trial.py" --compiler "$SPX" \
    --scratch "$SCRATCH" > "$SCRATCH/$trial.json" || exit 1
  "$PYTHON" -I -B "$v/${trial}_trial.py" --compiler "$SPX" \
    --scratch "$SCRATCH" --verify "$SCRATCH/$trial.json" || exit 1
done
"$PYTHON" -I -B "$v/reuse_trial.py" --compiler "$GRAPH_CLI" \
  --scratch "$SCRATCH" > "$SCRATCH/reuse.json"
```

- [Integer trial](integer_trial.py) intercepts Vera 0.2.11's private
  `_run_trials` only to record the arguments and outcomes of actual executions.
  It restores that function after each call. If the private interface,
  generator bounds or seed values change, recheck the experiment.
- [Palette trial](palette_trial.py) reruns Vera, supplies the observed seed
  list to SEMAPRAX and reconstructs every untested pair independently.
  Both trial drivers can check a fresh run against its saved bytes. Compiler,
  source, solver and Python tool identities must match.
- [Reuse trial](reuse_trial.py) times complete four-proposal operations,
  including setup. It requires the same evidence for ordinary, reused,
  grouped and independently regenerated results. Timings vary. A separate
  run counts processes, hashes, graph calls and proof work.

## Rotating preview sessions

[Fast trial](fast_trial.py) repeats the [seven-proposal study](../../../docs/VERA-ALTERNATIVES-REVIEW.md)
on the same sources. Use the trusted Python, private absolute scratch and
LSP package directory from [the setup](#inputs-and-trust). Run one trial
at a time from the repository root.

```sh
export TMPDIR="$SCRATCH"
trial=benchmarks/cross-language-v1/vera/fast_trial.py
"$PYTHON" -I -B "$trial" --compiler "$SPX" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" > "$SCRATCH/fast.json"
```

By default, the fast path retains a bounded copy of selected tool files
and compares fresh reads against those bytes. The baseline uses the
ordinary incremental batch. With a compiler supporting
[graph batches](../../../docs/GRAPH-BATCH-V1.md), adding `--graph-batch`
groups the fast path's graph requests. To measure a worker instead, use
`--resident` and supply the matching library. These flags are exclusive.

### Build and measure the private worker

Run the [offline builder](../../../scripts/graph_review/build_worker.py)
in a trusted Unix checkout with cached dependencies and a private Cargo
target under this worktree. It selects the artifacts from one Cargo JSON
stream, refuses ambiguity, checks their hashes across the link, and
requires a new destination. Keep the same target until measurement ends.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
"$PYTHON" -I -B scripts/graph_review/build_worker.py \
  --output "$SCRATCH/preview-worker" > "$SCRATCH/build.json"
LIB=$(jq -er .library "$SCRATCH/build.json")
"$PYTHON" -I -B "$trial" --compiler "$SCRATCH/preview-worker" \
  --resident --library "$LIB" --scratch "$SCRATCH" --lsp-dir "$LSP_DIR" \
  > "$SCRATCH/resident.json"
```

The [private driver](../../../scripts/graph_review/preview_worker.rs)
handles both ordinary calls and [resident requests](../../../scripts/graph_review/preview_worker.py).
Both SEMAPRAX modes and the cold oracle use **the same executable**. The
worker starts once per fresh fast session. The capture records the
executable, library, Rust source and client hashes. The library digest
identifies the supplied input. Reproducing the link step requires the
corresponding toolchain and dependencies. These timings apply to this
driver and workload.

### Reading the results

- The [earlier capture](alternatives-batch.json) supplies the order, full
  source digests and expected decisions. Generate an independent cold
  SEMAPRAX report at every position, including repeats. Require identical
  status codes and full serialized bytes. Compare Vera's seven serialized
  replies against the [adapter](incremental_trial.py) that independently
  rechecks every edit in a fresh session. All oracle work runs outside
  the measured intervals.
- Rotate baseline, fast and Vera across three runs per workload. Each
  starts a fresh session in a warmed Python process. Initialization includes
  baseline verification and any acceleration or worker startup. Preview
  includes packet construction and all seven responses. Vera receives
  decoded sources and its replies are serialized within this interval.
  Teardown includes context exit and session release. All durations use
  nanoseconds. Median total is the median of individual totals.
- Separate untimed runs check proof, solver, contract, cache and replay
  counts. `compiler_processes` counts one-shot calls in the preview interval.
  In resident mode, the expected worker work is four graphs with repeated
  inputs or seven with distinct inputs, including the witness graph, plus
  one interpretation and one trace. `compiler_hashes` counts digest calls.
  The fast path can still read the entire executable when this count is
  zero. See `acceleration.compared_bytes` for tool comparison traffic.
- SEMAPRAX also checks compatibility with the original contracts and
  replays a failure. Vera's `ok` accepts the weakened promise. This trial
  measures those different workflows on matching edits. It does not model
  the latency of a single interactive keystroke.

### Use one worker from the baseline onward

With the [private worker build](#build-and-measure-the-private-worker),
the following command also prepares the saved baseline in that worker.
Use the same worker binary and matching SEMAPRAX library for both resident
experiments. Keep the unstripped library path even if the worker has been
stripped. The recipe above uses the development library with panic abort
and 512 codegen units, then strips symbols from the driver.

```sh
"$PYTHON" -I -B "$trial" --compiler "$SCRATCH/preview-worker" \
  --resident --one-start --library "$LIB" --scratch "$SCRATCH" \
  --lsp-dir "$LSP_DIR" > "$SCRATCH/one-start.json"
```

Compare `medians.*.total_ns` for startup-inclusive costs. Every timing
sample covers one fresh session, all seven proposals and shutdown.
SEMAPRAX's `counts.*.setup` records a separate instrumented initialization.
For the ordinary baseline it must observe one compiler launch serving the
baseline graph. For `--resident` alone it must also observe a second
launch for the worker. With `--one-start` the fast path must launch exactly
one worker and request one baseline graph through it. The initial graph
appears in `counts.fast.setup_cache.worker_graph`. Preview counters exclude
that first graph and must show no further worker launches. All SEMAPRAX
modes check the nine baseline functions, including the entry point, and
must agree on the solver work during setup.

### Check every worker reply with the standard CLI

Set `SPX` to the ordinary SEMAPRAX executable built with the same compiler
library. This check compares the actual strings and statuses before
recording their digests. It invokes the standard CLI in fresh directories
outside the timing run. The two executable identities must differ.

```sh
"$PYTHON" -I -B benchmarks/cross-language-v1/vera/compare_worker.py \
  --cli "$SPX" --worker "$SCRATCH/preview-worker" --library "$LIB" \
  --scratch "$SCRATCH" --lsp-dir "$LSP_DIR" > "$SCRATCH/compared.json"
```

See the [local timing capture](resident-session.json), [CLI comparison](resident-cli.json)
and [interpretation](../../../docs/VERA-RESIDENT-REVIEW.md).
