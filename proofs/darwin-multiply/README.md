# Checked multiplication in a linked Darwin arm64 function

The [source](multiply.spx) defines `lib.multiply(a: i64, b: i64)`.
For example, 3,037,000,499 squared fits a signed 64-bit result. The next
integer squared overflows. The depth check precedes even a product of
zero with zero.

| First matching condition | Return | Result storage |
| --- | --- | --- |
| Unsigned entry depth ≥ 256 | `semaprax.runtime.v1` code 1 | Unchanged |
| Mathematical product outside [−2⁶³, 2⁶³−1] | `semaprax.arithmetic.v1` code 3 | Unchanged |
| Otherwise | Success token 0 | Exact signed product |

## From SEMAPRAX to linked instructions

[The emitter](emit.rs) uses the compiler's ordinary parse, verification,
HIR resolution, formatter, graph, interpreter and native C paths. It
requires canonical source and checks each interpreter envelope against
that source. The [replay](replay.py) pins the input and graph bytes, checks
the persistent declaration, i64 operands, result and checked multiplication
status source, then pins the generated C before compiling it with the
[private C driver](driver.c). The driver exposes one status-returning
function and checks restoration of entry depth and a sentinel on failure.
The command and evidence helpers come from the [division study](../darwin-division/validate.py).

The [local receipt](local.json) includes a 13 × 13 operand matrix, including
both signed extremes, zero, opposite signs and the adjacent square roots at
the overflow boundary. Python arbitrary-precision arithmetic agreed with
the interpreter and native result on all 102 products and 67 overflows.
Twelve further native calls cover four operand pairs at depths 255, 256
and 2³²−1. This includes an overflowing product at the first refused depth.

## Why the high half decides overflow

[Lean](Multiply.lean) proves that the mathematical product of two signed
64-bit operands fits in a signed 128-bit word. The low half is the 64-bit
modular product. Sign-extending this half reproduces the entire word
exactly when the mathematical product fits in i64. The final theorem gives
the ordered result or error, including the depth check. Replay checks all
four axiom inventories.

[The instruction validator](multiply.py) binds the Mach-O header, symbol
and indirect tables, stub for `bzero`, GOT address, whole image and
`_multiply_call` at unslid addresses [0x1000004e0, 0x100000664).
Only admitted frames reach these linked instructions.

| File offset | Instruction | Meaning |
| --- | --- | --- |
| 0x568 | `MUL X8,X1,X2` | Low half of the product |
| 0x56c | `SMULH X10,X1,X2` | High half of the signed product |
| 0x570 | `CMP X10,X8,ASR #63` | Compare high half to 64 copies of bit 63 |
| 0x574 | `B.EQ` | Take the success branch if equal |

Z3 checks the control flow for **every** 128-bit word and every unsigned
32-bit entry depth. The actual product is one such word. The validator
requires that both multiply instructions read the original operands in
the same order and write the corresponding halves of that one word.
This permits substituting Lean's exact product without asking the solver
to bit-blast nonlinear multiplication. The branch condition is derived
from the actual comparison operands, independently of the sign-extension
predicate used to partition the paths.

All three path predicates must be satisfiable and form a partition.
Every branch must be determined. The traces reach all 85 instructions
before the last four invariant-failure blocks in this 388-byte wrapper.
Loops, transfers to those blocks, unmodeled instructions and unknown
solver answers are rejected. The checks cover depth restoration, SP,
X18–X30, status push arguments, arithmetic detail attachment and return
token. The product is written exactly once on success after restoring
depth. Neither failure path writes to the output.

## Trusted assumptions

The [decoder](../darwin-countdown/decode.py),
[register and stack model](../darwin-countdown/state.py),
[call helpers](../darwin-countdown/machine.py) and the additional word
rules are trusted descriptions of this instruction subset. Only Z from
the shifted compare is used by the adjacent branch. The link between
these rules, Lean's product and the selected source graph is reviewed
manually. The verifier, toolchain, harness, Z3 and Lean kernel are trusted.

- Assume Darwin arm64 calling conventions, little endian memory, correct
  dynamic binding, a conforming loader and page-aligned slide. Context,
  arena, output, stack and image are live, disjoint, aligned and free of
  address wrap and interference. There is stack space for the 96-byte
  frame and callees. Stack bytes and selected external locations are
  modeled separately. The context entries pointer, length and depth are
  at offsets 24, 36 and 80. The record stride is 0x548.
- A valid context has space to push one status. Push succeeds, copies the
  normalized status, preserves depth and entries pointer, and writes a
  nonzero token equal to the new length, with a clear detail flag on
  the new record. Imported `bzero` clears the specified 1,024 bytes.
  Both calls preserve unrelated memory and obey the ABI. Volatile
  registers are treated as clobbered.
- The proof begins at the private wrapper. Startup, I/O, argument parsing,
  runtime bodies, dynamic resolution and arena exhaustion are outside
  its scope. This is local evidence for the selected image only. It
  establishes no general compiler theorem or public callable ABI.

## Local replay

On Apple silicon, set `LIB` to the absolute path of the matching development
`debug/deps/libsemaprax-*.rlib` with unwinding enabled. Use a private
`CARGO_TARGET_DIR` under this checkout’s `target`.
Set `PY` and `LEAN` to trusted absolute paths and `SCRATCH` to an existing
private absolute directory. The archive used rustc 1.98.0, Apple Clang
21.0.0 (clang-2100.1.1.101), Python 3.13.13, Lean 4.34.0 and z3-solver
5.5.0.0. The helper links the existing development library. The receipt
binds that helper by hash and makes no assertion about the checkout HEAD.
Run these focused steps individually from the repository root.

```sh
export TMPDIR="$SCRATCH" LEAN
export HELPER="$SCRATCH/emit"
p="$PWD/proofs/darwin-multiply"
rustc --edition=2021 \
  --extern semaprax="$LIB" \
  -L dependency="$CARGO_TARGET_DIR/debug/deps" "$p/emit.rs" -o "$HELPER"
set -- --helper "$HELPER" --clang /usr/bin/clang --lean "$LEAN" --scratch "$SCRATCH"
"$PY" -B -I "$p/replay.py" "$@" > "$SCRATCH/first.json"
"$PY" -B -I "$p/replay.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/again.json"
cmp "$SCRATCH/first.json" "$SCRATCH/again.json"
"$PY" -B -I "$p/test_multiply.py" -v
```

With identical tool and helper bytes use `--verify "$p/local.json"` to
recheck the archive. Rebuilding the helper at another path can change
its digest. A different image requires fresh layout review. A stale
receipt fails with exit 2 and empty stdout. [Mutation tests](test_multiply.py)
alter graph, emitted C, instruction, linkage, status and receipt bytes.
Modified executables are never launched.
