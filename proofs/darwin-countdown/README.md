# Translation validation for a linked Darwin arm64 countdown

Use this local experiment to answer a narrow question. Given the production
native compiler's linked executable for [this program](../../benchmarks/cross-language-v1/vera/recursion/good.spx),
does every admitted recursive frame respect the source result and the runtime
depth limit under the contracts below?

## Reproduce

Use a trusted private scratch directory on the build volume, a Darwin arm64
host, Python 3.13 with `z3-solver` 5.5.0.0, Lean 4.34.0 and the ordinary
SEMAPRAX compiler and clang. Set `PYTHON`, `SPX`, `LEAN` and `SCRATCH` to
absolute paths. Run from the repository root, one command at a time.

```sh
proof=proofs/darwin-countdown
source_file=benchmarks/cross-language-v1/vera/recursion/good.spx
validate_countdown() {
  "$PYTHON" -I -B "$proof/verify.py" --compiler "$SPX" \
    --clang /usr/bin/clang --lean "$LEAN" --scratch "$SCRATCH" "$@"
}
validate_countdown --source "$source_file" > "$SCRATCH/one.json"
validate_countdown --study > "$SCRATCH/study.json"
validate_countdown --study --verify "$SCRATCH/study.json" > "$SCRATCH/replay.json"
cmp "$SCRATCH/study.json" "$SCRATCH/replay.json"
```

`--study` generates six sources from the pinned fixture by replacing only
the positive argument in `main`. `--source` accepts exactly the same bytes
with a canonical decimal literal in 1 through 65535. Zero can remove the
helper during optimization. A different valid compiler layout may also
be refused. Exit 0 means the checks completed, including an expected
depth failure where applicable. Exit 2 means refusal. `--verify` rebuilds
and recomputes all evidence, comparing every byte. Compiler, solver, host,
linker output or helper changes can invalidate a prior receipt. The
[v4 receipt](study-v4.json) includes the linked entry, runtime and exit
checks. Use the optimized companion CLI from the [parallel startup study](../../benchmarks/cross-language-v1/vera/PARALLEL.md)
to repeat this profile. The [v3 receipt](study-v3.json) covers the helper
through RET with the status operation supplied as an ABI contract. The [v2 receipt](study-v2.json) covers the earlier
transfer and conditional return paths.
The [v1 receipt](study.json) preserves the earlier study without those checks.

Only use trusted tools, installed libraries, sources and private directories.
The driver executes a new compiler output after validation. It accepts no
prebuilt binary. It does not sandbox tools, authenticate a distribution or
provide a safe way to run hostile binaries. No receipt authorizes a build,
release, transaction or runtime action.

## How to inspect the result

1. `verify.py` checks [source induction](../../scripts/graph_review/INDUCTION.md),
   authenticates the interpreter envelope and invokes `build --target native`.
   The report binds the compiler, source bytes, checked graph, revision,
   proof tools, Lean output, full Mach-O image and its instruction section.
2. `macho.py` checks the thin image, mapped ranges, entry, symbol and
   indirect tables. `decode.py` reads little-endian A64 words. The checker
   validates the imported call stubs through their GOT slots. It does not
   use printed assembly as input.
3. `state.py` tracks stack bytes, register widths, flags, the image slide,
   in-frame addressing, link register and preserved registers. Unknown
   instructions, symbolic branches with two possible outcomes, unmatched
   calls, repeated PCs, solver uncertainty and uninitialized reads refuse.
   Stack checks compare the saved guard with an independent current value
   before assuming it remains intact. Calls invalidate volatile registers.
4. `machine.py` splits the signed input and entry depth into five nonempty
   cases. Z3 checks coverage and proves each reached branch and terminal
   obligation in the bit-vector model. Each path is limited to 180
   instructions and each solver query to three seconds. Counts describe
   a single frame with summarized calls. They are not timing measurements.
5. [Countdown.lean](Countdown.lean) separately proves totality, soundness,
   result publication, depth restoration and the exact boundary by induction
   over natural numbers. The driver pins this file and checks the five
   printed axiom inventories. A second generated Lean unit specializes the
   linked words and proves [the main outcome](#linked-main-and-status-publication).
   The correspondence of the instruction models to A64 is reviewed outside
   Lean's kernel.
6. Finally the driver executes the unchanged linked image and compares its
   exit, stdout and stderr with the predicted result and checked interpreter
   outcome. Failure of any layer refuses the receipt.

## Frame contract

Let `d` be entry depth, in 1 through 256, and `x` an arbitrary signed i64.
The ceiling check precedes the requirement. The frame restores depth, SP,
x19 through x29 and the link register. It preserves reserved x18 and makes
exactly one zero-result store on success. A failure leaves caller output
untouched. Each row gives the local obligation.

| Case | Required behavior |
| --- | --- |
| `d = 256` | Submit the runtime depth status and return the resulting nonzero token, even at `x = 0`. |
| `d < 256, x < 0` | Format the original argument and invoke the requirement handler for `lib.down` and `x >= 0`. |
| `d < 256, x = 0` | Admit one frame, return zero and restore depth. |
| `0 < x < 256 − d` | Establish the recursive target, argument `x − 1`, fresh output and depth `d + 1`. Apply the smaller successful case and check publication. |
| `d < 256, x ≥ 256 − d` | Establish the smaller failing case and propagate its exact token. |

The step compares against remaining capacity to avoid overflowing `x + d`.
The induction hypothesis applies only after checking strict signed descent,
the child depth and the child's capacity classification. The entry wrapper
initializes a fresh context at depth one, checks the helper outcome, then
prints zero or diagnoses depth exhaustion and exits 73.

## Trusted boundary

- Reviewed Python reader, instruction semantics and proof orchestration,
  Z3, Lean installation, ordinary macOS loader mappings and named imports.
  The image slide is page aligned. Link metadata, code signing and dynamic
  binding are trusted where the reader does not independently check them.
- Valid ABI arguments, aligned, disjoint live stack frames, context, arena
  and output, no address wrap, sufficient stack, stable canary, no external
  interference and normal memory accesses. The validator uses symbolic
  base addresses and requires fixed offsets within known regions.
- The single-frame symbolic executor uses summaries for runtime calls.
  The linked Lean model additionally checks the one-slot depth push and
  reached ASCII validator path. The negative-argument requirement handler
  remains outside the nonnegative linked proof.
- Successful C formatting, string comparison and I/O with the checked
  arguments, ordinary ABI clobbers and no asynchronous termination.
  Other runtime failures and machines are outside the claim.

## Focused controls

Build two trusted fixtures in a fresh directory, using the same toolchain.
Overrides in `test_machine.py` affect only data read by the checker.

```sh
fixture=$(mktemp -d "$SCRATCH/controls.XXXXXXXX")
sed 's/down(3)/down(255)/' "$source_file" > "$fixture/limit.spx"
"$SPX" build "$source_file" --target native -o "$fixture/ok"
"$SPX" build "$fixture/limit.spx" --target native -o "$fixture/limit"
LEAN="$LEAN" SPX_MACHO="$fixture/ok" SPX_EXHAUSTED="$fixture/limit" \
  "$PYTHON" -I -B -m unittest discover -s "$proof" -v
```

The tests use offsets within the recorded helper and entry and assert the
original instruction before mutation. A toolchain change may require
reviewing these offsets. Tests requiring absent fixtures are skipped.

## Kernel-checked recursive transfer and return paths

For each executable, [the driver](transfer.py) extracts the linked helper
address and instruction words. A generated Lean document checks the address
range, alignment and exact word lists, then specializes the theorems below.
The receipt records the words and digests of the theorem source and axiom
inventory. The verifier pins the Lean files and the Python generators.
It rejects missing proofs, warnings, changed words or an unexpected axiom
inventory.

- [Transfer](Transfer.lean) executes ten A64 instructions starting at
  helper offset `0xb4`. For every admitted positive signed argument it
  proves the incremented depth store, guard outcomes, saved argument,
  decrement, cleared child result slot, context and output pointers,
  target of the recursive call and link register.
- [Return](Return.lean) fetches 17 instructions by helper-relative offset,
  including the same zero test as the transfer path. A zero input and a
  successful child restore depth and publish zero. Failure preserves the
  nonzero status and caller output. All three paths end at `0x84`, just
  before the shared stack-guard epilogue.
- `recursive_return` composes both paths with [the frame relation](Countdown.lean).
  Its child hypothesis supplies the frame postcondition on the actual
  smaller argument, the restored child depth, and either a zero result
  slot on success or a nonzero 32-bit status. Caller depth is 1 through 255.
  `total_outcome` obtains the separate mathematical outcome by induction.
- [Frame](Frame.lean) checks 15 entry and 12 exit words. It tracks saved
  x19–x22 and x27–x30, reserved x18, the stack pointer, depth, return status
  and canaries. It proves both depth destinations, the branch to the guard
  failure call site and the restoration of registers and stack through RET
  when the guard matches.
- [Exhaustion](Exhaustion.lean) checks the remaining 17 words from `0x3c`
  through `0x7c` as one block. The validator checks the linked strings and
  reads the status payload. Lean checks the words, payload and BL destination.
  The block assumes the status arena returns one and writes a nonzero 32-bit
  token. It models the token load and conditional branch past publication.
  The separate bit-vector validator checks the individual instructions.

### Recursive execution

The generated `MachineRun` relation connects linked entry, transfer, child
execution, publication and exit. On success the zero case executes through
RET. For a positive argument the child inherits the actual BL link register
and saved argument. Its restored PC selects the continuation. Induction
derives the child result and restored depth. `modeled_isolation` derives
the handoff conditions from the frame fields and stack arithmetic.
`machineRun_closed` constructs a finite execution for `n + d < 256`.

When `n + d ≥ 256`, `failure_run` inducts on the number of frames left
before the limit. The ceiling frame invokes the modeled status operation.
Every parent returns the same token without changing the caller output.
`linked_countdown` joins both executions to [the source relation](Countdown.lean).
For a nonnegative signed argument `n` and entry depth `1 ≤ d ≤ 256`,
it requires an aligned stack with at least `1120 × (min(n, 256 − d) + 1)`
bytes available, nonwrapping addresses and an unchanged guard.
Both outcomes restore the entry depth, stack pointer and return PC.

These 70 distinct instruction locations belong to one linked helper layout.
The model uses separate immutable frames and named memory slots. It assumes
physical storage separation, readable mapped data, the loader and ABI,
the status arena contract, correct Mach-O extraction and correspondence
between the modeled operations and A64. It does not derive process entry,
runtime internals or arbitrary source lowering in Lean.

[Negative controls](test_transfer.py) mutate the decrement, call target,
depth and publication branches, stack adjustments, canary checks, status
record pointers, runtime destination, register restoration and RET as inert
words. They also reject truncated code and changed status strings. The test
command above sets `LEAN` and `SPX_MACHO` to enable them.

## Linked main and status publication

The [v4 study](study-v4.json) validates six concrete images. The reader
extracts words and data from each image. The combined Lean unit includes
the previous 70 helper locations and these four groups.

| Block | Distinct locations | What is checked |
| --- | ---: | --- |
| [Main entry](Entry.lean) | 30 | Stack allocation, context, depth one, empty single-slot arena, source literal, helper call and continuation |
| [Status push](Arena.lean) | 85 | Fixed record fields, capacity, slot offset, copy, detail reset, count and token stores |
| ASCII domain validator | 12 | Reached ASCII loop and return for the fixed runtime domain |
| [Main continuations](Exit.lean) | 60 | Result selection, format and call targets, guard, stack restoration, exit code and RET |

The 257 locations are a union of bound words, including untaken branches.
They do not represent a dynamic instruction count. The model uses
instruction steps and specialized block semantics for the admitted layout.
The reader also checks imported stubs and data slots. Check
[entry.py](entry.py), [arena.py](arena.py) and [exit_path.py](exit_path.py)
for the extraction boundaries.

[Runtime.lean](Runtime.lean) applies the actual entry conditions to the
publication model. Given the initialized one-slot arena and the checked
record, the modeled push returns one, commits count one and writes token
one. The helper's generic status result is specialized to that token.
A full or missing arena refuses. Only the fixed ASCII domain is covered.
[Outcome.lean](Outcome.lean) joins each helper return to its continuation
and the countdown relation. For arguments through 254 the model returns 0
and prints `0` followed by a newline. At 255 and above it returns 73 and
reports the 256-frame limit on stderr. These claims require successful
validation of the concrete literal and linked layout.

The proof starts at the linked main entry with the loader and ABI already
in force. It assumes a stable guard, disjoint mapped storage, a live
context and at least `2560 + 1120 × (min(argument, 255) + 1) + 80` bytes
of stack plus any stack needed by imports. It assumes ordinary behavior
of `strcmp`, `memcpy`, `bzero`, `printf` and `fprintf`. It models their
effects and checks call targets. It does not verify libc, hardware, dyld,
arbitrary backend lowering or the correctness of the Python extractor.
The native run after validation checks actual status, stdout and stderr
against the checked interpreter outcome and the expected host observation.
