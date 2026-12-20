# A small compiler written in SEMAPRAX

[compiler.spx](compiler.spx) translates one postfix expression into a pure
SEMAPRAX module. Each instruction produces one named temporary. The translator
reads a file and writes source. It never evaluates or runs the supplied text.

## Run the checked example

From the repository root, set `SPX` to the absolute path of a trusted
SEMAPRAX executable. The hosted check uses Linux x86-64 release v0.10.1,
Python 3 and a native Clang toolchain.

```sh
bash proofs/postfix/walkthrough.sh "$SPX"
```

The [script](walkthrough.sh) copies the four fixtures into a temporary directory.
It checks the compiler and its formatting, builds the native translator and
compares its output byte for byte with [sample.spx](sample.spx). It then
checks the generated module and its formatting, validates the translation
independently, and verifies that unpacking a compact response reproduces the
full trace. Only then does it run the checked example in the interpreter.

[The sample](sample.post) adds 1 and 2, multiplies by 7 and negates the
product. The focused trace shows the first three instructions. Row
`[2,4,"+",[0,1],3]` means instruction 2 at byte 4 adds the results of
instructions 0 and 1 to get 3. The final result is `-21`.
[The rejected input](rejected.post) tries to subtract with one operand.
The script requires exit 2, empty stdout and exactly `invalid expression`
followed by LF on stderr.

## Input and failure behavior

Pass one readable relative UTF-8 file. Each ASCII digit pushes its own value,
so `72-` means 7 minus 2. Operators `+`, `-` and `*` take two values,
and `~` negates one. Space, tab, CR and LF are ignored. The language permits
128 input bytes, 31 instructions and eight live stack entries at most. A
complete program must leave one value. Malformed expressions and wrong
argument counts use the refusal above. File and decoding failures belong to
the runtime. The size check occurs after reading the file. It does not bound
file I/O or protect against oversized reads. The example assumes working
output streams and does not check for a short write.

## Retrieve just the needed instructions

```sh
tools=benchmarks/cross-language-v1/repair_context
src=proofs/postfix/sample.post
out=proofs/postfix/sample.spx
python3 -B "$tools/postfix_trace.py" "$src" "$out" --at 2
(
  set -eu
  demo=$(mktemp -d)
  trap 'rm -rf -- "$demo"' EXIT
  python3 -B "$tools/postfix_recipe.py" --pack "$src" "$out" > "$demo/recipe.json"
  python3 -B "$tools/postfix_recipe.py" --unpack "$demo/recipe.json"
)
```

Omit `--at` for the full trace. Rows use zero-based instruction and byte
offsets. The compact recipe carries the exact expression, including whitespace,
and a digest over both length-prefixed inputs with a schema prefix. A local
reader renders the module and validates it before returning the trace. Supply
`--expect` with a previously trusted binding to pin either trace retrieval or
unpacking to a particular pair. An untrusted sender can replace both data and
digest. The digest confers no authority.

## Check the mathematical model

With Lean 4.34.0 already installed, use its absolute binary path in `LEAN`.
These commands need no package download.

```sh
(
  set -eu
  demo=$(mktemp -d)
  trap 'rm -rf -- "$demo"' EXIT
  cp proofs/postfix/{Model,Registers,Bindings}.lean "$demo/"
  cd "$demo"
  export LEAN_PATH=.
  for unit in Model Registers Bindings; do
    "$LEAN" -j1 -o "$unit.olean" "$unit.lean"
  done
)
```

[Model.lean](Model.lean) proves tree and stack agreement, with every
intermediate in the signed i64 range for the bounded tree.
[Registers.lean](Registers.lean) proves the arithmetic used to encode temporary
identifiers. [Bindings.lean](Bindings.lean) connects a stack of references and
a store to the stack of values, including missing operands. These theorems
do not establish that the parser, renderer or machine code implements the
model. The [focused workflow](../../.github/workflows/opt-postfix.yml)
checks the model and independently runs the examples. See the
[review](../../docs/RATTLE-EIGHTH-REVIEW.md) for the observation records,
exact coverage, measured costs and limits.

## Build and check actual x86-64 programs

A second compiler, [x86.spx](x86.spx), translates the same input directly
to instruction bytes in lowercase hex. The [Linux replay](../../benchmarks/cross-language-v1/repair_context/x86_replay.py)
decodes that transport, constructs an ELF64 image and asks Lean to check
the actual byte list before running each of the nine fixed examples. The
first compiler still emits SEMAPRAX source. Both examples remain separate
from the production compiler backends.

For an isolated x86-64 Linux worker with the toolchain above, set `LEAN`
to the absolute Lean 4.34.0 binary and `SPX` to the verified SEMAPRAX
v0.10.1 executable. Use Python 3.11 or newer. From the repository root
run these focused checks one at a time.

```sh
tools=benchmarks/cross-language-v1/repair_context
python3 -B "$tools/x86_grammar.py" --semaprax "$SPX"
python3 -B "$tools/x86_replay.py" --semaprax "$SPX" --lean "$LEAN"
```

The grammar check never runs the generated programs. The second command
executes only the fixed verified images, with no path option for supplying
arbitrary ELF input. The [machine record](x86-observations.json) contains
the complete image digests, exact eight-byte outputs and module identities.
For the sample, `ebffffffffffffff` decodes to signed −21 in little-endian
order. A successful process returns status zero.

### Direct Rattle comparison

The manual [OPT expression machine code workflow](../../.github/workflows/opt-x86.yml)
is the reference reproduction route. It needs a disposable x86-64 Linux
runner with AVX2, Docker, systemd and network access during provisioning.
It checks all eight upstream source digests, the community image and compiler
identities, and the resulting CLI digest. It builds upstream `exprc` with
`--unproved`. The pinned image is a third-party distribution. Use an isolated
worker with no secrets or writable project mount for guest execution.

The workflow then runs the [paired reader](../../benchmarks/cross-language-v1/repair_context/exprc_pair.py)
with `--exprc` pointing to the freshly built CLI. It checks the generated
images against the [published inventory](exprc-observations.json) before
running them. Without that argument the reader measures inputs only and
returns null execution fields. It uses tiktoken 0.12.0 with both vocabularies
cached. The final [evidence check](../../benchmarks/cross-language-v1/repair_context/x86_evidence.py)
accepts the fresh machine and paired JSON files in that order. It decodes
the two output conventions independently and compares the stable fields to
the published inventory. Only the host-linked SEMAPRAX translator binary
digest may vary. Each emitted image remains pinned.

See the [ninth review](../../docs/RATTLE-NINTH-REVIEW.md) for what the
theorems cover and how much the whitespace policy changes the comparison.

## Check write failures, stack memory and an independent processor model

The [x86 process and memory workflow](../../.github/workflows/opt-machine.yml)
is the current reproduction route for the checked output routine. It uses
the same x86-64 Linux worker prerequisites as the direct comparison. The
first model pass reconstructs the original SEMAPRAX images and compiles the
same nine inputs through the pinned upstream Rattle CLI. It requires every
image hash to match its published inventory before execution. The guest
runner uses one CPU and thread, two seeds and no guest network or write box.

The second pass builds the SEMAPRAX emitter, obtains each arithmetic payload
and uses `link_checked` to add a write-result check. `link` is retained to
reproduce the earlier images. Use the checked variant for new demonstrations.
The runner creates a new temporary directory for the Lean modules and
per-image proofs. It checks outputs natively, sends them to `/dev/full` to
require failure and compares normal results with the independent processor
model. A partial write can leave a visible prefix. Check both exit status and
the full eight-byte length before decoding a result.

The workflow verifies downloads before running the comparison. Run its guest
commands only inside a disposable isolated Linux worker. The upstream runner
forwards some guest operations to the host. A pinned digest lets a reader
identify a build and provides no assurance about who built it. The
[tenth review](../../docs/RATTLE-TENTH-REVIEW.md) describes the stack
simulation, model assumptions and execution receipts.

## Decimal Linux process proof

The [decimal process experiment](../../docs/RATTLE-ELEVENTH-REVIEW.md)
uses a separate Lean distribution. Keep the existing `lean-toolchain` for
the binary-word proofs. To reproduce this comparison on an isolated
x86-64 Ubuntu 24.04 runner, follow the steps in
[opt-process.yml](../../.github/workflows/opt-process.yml) in order.
Provisioning requires network access. The workflow pins the Rattle
checkout, release compiler, community runner, Lean archive and Rattle
CLI build. Only the demo theorem's dependencies are built with Lake.

From `benchmarks/cross-language-v1/repair_context`, with the three build
directories from that workflow on `LEAN_PATH` and absolute paths to the
verified tools, the replay commands inside their resource limits are

```sh
python3 -B process_proof.py --semaprax "$SPX" --lean "$LEAN" \
  --images "$WORK/images.json" > "$WORK/proof.json"
python3 -B decimal_pair.py --exprc "$EXPRC" --runner "$RUNNER" \
  --images "$WORK/images.json" > "$WORK/decimal.json"
python3 -B process_evidence.py "$WORK/proof.json" "$WORK/decimal.json" "$WORK/images.json"
```

Use a fresh private `WORK` directory. The image file is create-only.
The second command checks the whole fixed inventory against the previous
Rattle receipt before executing either side. The final comparison binds
the freshly generated Lean statements, complete ELF bytes, ordered cases,
outputs, runner, seeds and proof dependencies to the published records.

## Independent backends

The [twelfth review](../../docs/RATTLE-TWELFTH-REVIEW.md) covers the two
standalone SEMAPRAX encoders and validation of the released native and
Core Wasm backends. The encoders accept one relative path containing the
instruction plan that `portable.spx` prints. Each writes one line of
lowercase hex. In a fresh private directory containing these three source
files and `sample.post`, use the absolute path to the released compiler.

```sh
"$SPX" build portable.spx --target native -o "$PWD/plan"
"$SPX" build elf.spx --target native -o "$PWD/direct"
"$SPX" build folded.spx --target native -o "$PWD/folded"
./plan sample.post > sample.plan
./direct sample.plan > direct.hex
./folded sample.plan > folded.hex
```

Generating the files requires only SEMAPRAX and its native toolchain.
There is no host assembler step for the generated guest. The
[focused Linux workflow](../../.github/workflows/opt-independent.yml)
specifies the separate Lean 4.33.1 proof environment. It builds the
upstream expression theorem, checks both independent models and runs
the following programs in order under isolated resource limits.

| Tool under `benchmarks/cross-language-v1/repair_context` | Inputs | Checks |
| --- | --- | --- |
| `production_replay.py` | SEMAPRAX, Lean | Canonical source, production native and Wasm instruction proofs and executions |
| `folded_compare.py` | SEMAPRAX, Lean, exprc, x86-run | Shorter print loop, Linux, two model seeds and write failures |
| `independent_proof.py` | SEMAPRAX, Lean, exprc | Complete direct images, grammar coverage, boundary cases and both tokenizers |
| `independent_evidence.py` | The preceding three JSON outputs in order | Published receipts, cross-backend identities and case inventories |

The first three programs take absolute tool paths. They use the
`LEAN_PATH` in the workflow, which includes the compiled local proof
modules and the three pinned upstream packages. The third program also
needs the two pinned token vocabularies in its offline cache. The drivers
refuse unknown artifacts and proof drift before the comparative launches.
Do not use the example to run untrusted binaries.

### Checking a new Wasm module

Use a canonical `module compiled` with the header and final return
spelling emitted by `compiler.spx`. Each of the one to 31 `i64` bindings
uses a single digit or an operation on earlier temporaries. See the
[proof boundary](../../docs/RATTLE-TWELFTH-REVIEW.md#general-guarantees-for-the-production-fragment).
Run the following from the repository root with absolute paths for the
compiler and Lean 4.33.1. Use a fresh output directory.

```sh
"$SPX" build test.spx --target wasm -o web
python3 -B benchmarks/cross-language-v1/repair_context/scalar_wasm_check.py \
  "$LEAN" test.spx web/app.wasm
```

The checker reads both files without executing the module. It checks the
wrapper and imports, reconstructs the operations from the function body
and asks Lean to verify the exact source projection and encoded bytes.
Success prints a JSON record of the checked inputs, proof sources and
axioms. Agreement includes checked arithmetic failure. An unsupported
encoding or proof failure exits unsuccessfully.

For the general native and Wasm theorems alone, run the following command.
Adding the verified Linux release compiler as a second argument also
replays the production examples under the [pinned Linux setup](../../.github/workflows/opt-refinement.yml).
This check requires no Rattle packages.

```sh
python3 -B benchmarks/cross-language-v1/repair_context/refinement_replay.py "$LEAN"
```

### Compile a new expression with the proved function

The [source compiler](SourceCompiler.lean) accepts the bounded postfix
notation from `portable.spx`. Its two binary modes write an x86-64 Linux
ELF to stdout. Invalid expressions return status 2 and no bytes. The
driver does not launch the file.

Use Lean 4.33.1 with the [pinned upstream libraries and local proof modules](../../.github/workflows/opt-source-proof.yml)
built as in the workflow. From this directory, write the output into
a fresh private directory and check the command status before using it.

```sh
work=$(mktemp -d)
printf '1 2 + 7 * ~\n' > "$work/input.post"
lean -j1 --run SourceDriver.lean direct "$work/input.post" > "$work/direct.elf"
lean -j1 --run SourceDriver.lean optimized "$work/input.post" > "$work/optimized.elf"
```

The `batch` mode accepts multiple relative input paths and writes each
pair as two comma-separated byte lists on one line. The line `- -`
indicates rejection. The [source replay](../../benchmarks/cross-language-v1/repair_context/source_replay.py)
checks both transports, proves the source-to-file equalities and then
runs the approved programs under isolation. See the [proof and benchmark
boundaries](../../docs/RATTLE-THIRTEENTH-REVIEW.md) before interpreting
any measurement.

### Packed decimal output

The [packed target](packed.spx) consumes the same `sample.plan` as the
[direct and folded targets](#independent-backends). In the same private
directory with the additional encoder source, use the following commands.

```sh
"$SPX" build packed.spx --target native -o "$PWD/packed"
./packed sample.plan > packed.hex
```

The result is a hexadecimal Linux ELF file with a trailing line feed.
The [focused workflow](../../.github/workflows/opt-packed.yml) checks the
[Lean process proof](Packed.lean), validates the exact files and runs the
three-way comparison in isolation. See the [experiment](../../docs/RATTLE-FOURTEENTH-REVIEW.md)
for the partial-write assumptions, input inventory and timing boundaries.

### Production register proofs and direct benchmark

[NativeISA.lean](NativeISA.lean) checks register effects against the pinned
x86 processor model. The [manual Linux workflow](../../.github/workflows/opt-native-isa.yml)
builds that dependency, regenerates the modules, checks new Lean obligations
against the exact linked instructions, then compares the same release files
with Rattle. A fresh run must reproduce the deterministic observations.
Launch times can vary.

With the two pinned tiktoken vocabularies cached locally and tiktoken
0.12.0 installed, run these focused checks from the repository root.

```sh
cd benchmarks/cross-language-v1/repair_context
python3 -B -m unittest test_release_pair
python3 -B release_report.py
```

The local recount checks the archived results and their binding to the
older release and Rattle records. It does not execute the binaries or run
Lean. See the [experiment](../../docs/RATTLE-FIFTEENTH-REVIEW.md) for the
distinction between expression notation and full compiler input.

### Standalone module compiler

With Lean 4.33.1 and `LEAN_PATH` set as in the
[manual workflow](../../.github/workflows/opt-module-target.yml),
build the pinned x86 proof dependencies and the local modules through
`ModuleTarget.olean`. From `proofs/postfix`, use a fresh directory for
the resulting x86-64 Linux ELF.

```sh
work=$(mktemp -d)
lean -j1 --run ModuleDriver.lean sample.spx > "$work/sample.elf"
```

A successful single-file invocation writes only the executable bytes to
stdout. Invalid modules produce status 2 and no bytes. The driver never
runs a submitted module. Batch mode accepts relative paths and writes
one comma-separated decimal byte list or `none` per input.

The [module theorem](ModuleTarget.lean) starts at exact canonical source
bytes. See the [experiment](../../docs/RATTLE-SIXTEENTH-REVIEW.md)
for the grammar limits, the [release branch proofs](HelperBranch.lean)
and the two independent timing comparisons. With the pinned tiktoken
cache available, recount the observations from the repository root.

```sh
cd benchmarks/cross-language-v1/repair_context
python3 -B -m unittest test_module_pair
python3 -B module_report.py
```

### Historical helper success and return replay

[`helper_finish.py`](../../benchmarks/cross-language-v1/repair_context/helper_finish.py)
checks helper symbol and release ELF hashes against `native-isa-observations.json`.
The [joined theorem](HelperPath.lean) connects arithmetic, the taken no-overflow
branch, the exact output store, the zero status and the jump to the
[epilogue](HelperJoined.lean). It checks the status transfer, scratch removal,
four saved-register pops and [return](HelperReturn.lean) with explicit
post-fetch instruction pointers. The generated `machinePath` theorem fixes
the operation, register pair, instruction width and displacement for each
observed symbol. Decoder lemmas separately bind these instructions to bytes.

The statement assumes non-overflow, ordinary user mode including disabled
CET, canonical targets, a mapped writable output and a valid mapped frame
and restart state after the store. A separate [preservation lemma](HelperMemory.lean)
covers disjoint mapped regions. The driver checks the stack layout separately.
These proofs start at the arithmetic instruction and supply post-fetch RIPs.
They do not model fetch, prove the function prologue, establish that every
caller provides such a frame or verify the overflow handler.

The [recorded replay](helper-finish-observations.json) checks 12 exact instruction
forms per symbol and audits the axioms of each proof. The driver rebuilds the
local modules in private scratch. With the pinned upstream proof dependencies on
`LEAN_PATH`, run from the repository root with an absolute Lean executable and
an existing absolute scratch directory:

```sh
python3 -B benchmarks/cross-language-v1/repair_context/helper_finish.py \
  --lean "$LEAN" --scratch "$SSD_SCRATCH" \
  --depth "$PWD/target/rattle-opt/tmp/r12/native5" \
  --multiplication "$PWD/target/rattle-opt/tmp/r12/native6" \
  --token-limit "$PWD/target/rattle-opt/tmp/r12/native7"
```

The `--extracted` option accepts three independently extracted raw helper
symbols at those input arguments instead. Their fixed hashes bind them to the
historical helper bytes; the receipt identifies the input as extracted bytes,
not an ELF or a fresh production build. The scratch files under `target/` are
local inputs and are not committed evidence. The script does not execute them.

To reproduce the symbol proof without local copies of the release ELFs,
use the inert hex strings in the checked observations. The driver admits
exactly three fixed 622-byte hashes and regenerates all Lean claims. Prior
verdicts, executable paths and other receipt data cannot select a proof or tool.

```sh
python3 -B benchmarks/cross-language-v1/repair_context/helper_finish.py \
  --lean "$LEAN" --scratch "$SSD_SCRATCH" \
  --from-receipt "$PWD/proofs/postfix/helper-finish-observations.json"
```

The checked run used Lean 4.33.1 with the x86-model dependencies from
[the pinned Rattle revision](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model).
Use only trusted dependencies on `LEAN_PATH`. The ELF and extracted-symbol
runs produced identical module audits, per-symbol generated Lean source
hashes and theorem inventories. Only the input kind and input hashes differ.
