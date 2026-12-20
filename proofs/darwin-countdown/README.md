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
[v2 receipt](study-v2.json) identifies the measured build and linked Lean checks.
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
   printed axiom inventories. The correspondence between the A64 executor
   and this relation is reviewed code outside Lean's kernel.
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
- The runtime implements its documented status operations. A fresh arena
  has one available slot. A successful depth push copies the checked fields,
  leaves detail absent and yields token one at entry. The requirement
  handler returns a nonzero token. The checker validates call sites and
  propagation. It assumes these callees' internals.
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
inventory. The verifier pins all three Lean files and the generator.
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

These are conditional proofs on reached states. They assume the indicated
registers and live, disjoint memory regions, the callee contract, correct
Mach-O extraction and correspondence of the modeled instruction subset
to A64. They do not prove reachability from process entry, arbitrary hardware
memory behavior, the epilogue, loader or source lowering. The wider symbolic
validator checks additional paths under the assumptions above.

[Negative controls](test_transfer.py) mutate the decrement, call target,
zero guard, depth restoration, status and result branches and publication
store as inert words. They also reject a truncated block. The test command
above sets `LEAN` and `SPX_MACHO` to enable them.
