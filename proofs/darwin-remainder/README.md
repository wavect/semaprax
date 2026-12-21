# Checked signed remainder on Darwin arm64

[The fixture](remainder.spx) defines `lib.remainder(a: i64, b: i64)`.
For example, `-7 % 3` and `-7 % -3` both yield −1. A nonzero remainder
has the dividend's sign. Even though the mathematical remainder of
−2⁶³ divided by −1 is zero, SEMAPRAX rejects the unrepresentable quotient
before attempting the operation.

| First matching condition | Return | Output |
| --- | --- | --- |
| Unsigned entry depth ≥ 256 | `semaprax.runtime.v1` code 1 | Unchanged |
| Divisor zero | `semaprax.arithmetic.v1` code 6 | Unchanged |
| Dividend −2⁶³ and divisor −1 | `semaprax.arithmetic.v1` code 7 | Unchanged |
| Otherwise | Success token 0 | `a - trunc(a / b) * b` |

## What the receipt covers

[The emitter](emit.rs) checks canonical formatting, verification and HIR
resolution and runs the ordinary graph, interpreter and C emission paths.
It verifies each interpreter envelope against the exact source.
[Replay](replay.py) pins the source, checked graph, generated C and private
[driver](driver.c). It checks the graph's persistent ID, binary operation
and operand identities, parameter and result types, and the cleanup
producer's ordered failure cases. The emitted `spx_rt_rem` guards zero
and overflow before C11 `%`. The driver includes the unchanged C with
a renamed process entry and calls the hex-encoded declaration from a
private, uninlined `remainder_call` wrapper. Apple Clang inlines the
generated function into that wrapper at O2.

At depth zero, replay compares interpreter and native results against
the signed magnitude oracle on the Cartesian square of
`{MIN, MIN+1, -7, -3, -1, 0, 1, 3, 7, MAX-1, MAX}`. The oracle uses
unbounded nonnegative modulus, restores the sign from the dividend and
separately checks the reconstruction identity with a truncating quotient.
The [local receipt](local.json) records 109 values, eleven zero errors and
one overflow. Twelve more native calls try depths 255, 256 and 2³²−1 on
`MIN % -1`, `MIN % 0`, `MIN % 3` and `-7 % 3`. The driver checks depth
restoration and a preserved sentinel on failure. Replay reuses the
[division inputs and process helpers](../darwin-division/validate.py)
and records SHA-256 digests of the tools, models, interpreter envelopes,
inputs, object and linked image.

## All inputs for one linked wrapper

[Remainder.lean](Remainder.lean) connects 64-bit signed division and
modular multiply-subtract to `Int.tmod` via `Int.tmod_def` and the
non-overflowing signed quotient theorem. It proves the ordered outcomes,
the truncating quotient rule and the signed magnitude formula. Replay
checks the theorem bytes and three axiom inventories.

[The machine model](remainder.py) checks the selected thin Mach-O header,
load commands, symbol tables, stub for `bzero` and its GOT address. It
binds the wrapper at unslid addresses `[0x1000004e0, 0x1000006a0)` and
the whole image by digest before native execution. Z3 checks that the
[five predicates](../darwin-division/linked.py) partition every 64-bit
operand pair and every 32-bit entry depth. The two success paths differ
because a minimum dividend requires a further comparison with −1.
Every path must be satisfiable and determine every branch. Unknown
answers, unmodeled instructions, loops and transfers to the last twelve
invariant-failure instructions are rejected. The traces together cover
all 100 preceding instructions in this 448-byte wrapper.

Only successes execute `SDIV X8,X1,X2` at offset 0x660 in the file
and `MSUB X8,X8,X2,X1` at 0x664. The model checks the exact words,
original inputs, admitted depth, nonzero divisor and absence of overflow
before using SMT signed division. A64 and SMT division by zero differ.
MSUB subtracts the old X8 times X2 from X1 modulo 2⁶⁴. The output must
equal the expression in the Lean theorem, be written exactly once after
depth restoration, and have zero status. Failures must return the fresh
token without publishing. The model checks the normalized push arguments,
schema, domain, code, class and retryability, and arithmetic detail writes
including `invalid remainder`. It checks restoration of SP, X18–X30 and
entry depth on every return.

## Trusted assumptions

- The [decoder](../darwin-countdown/decode.py),
  [register and stack model](../darwin-countdown/state.py),
  [call helpers](../darwin-countdown/machine.py) and the extra instruction
  rules describe the admitted words. For `CMN X2,#1` only the Z flag used
  by the adjacent `B.NE` is modeled. We trust the mapping between the
  checked graph, Lean terms and instruction semantics, the toolchain,
  verifier, Lean kernel, Z3 and harness.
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
p="$PWD/proofs/darwin-remainder"
rustc --edition=2021 \
  --extern semaprax="$LIB" \
  -L dependency="$CARGO_TARGET_DIR/debug/deps" "$p/emit.rs" -o "$HELPER"
set -- --helper "$HELPER" --clang /usr/bin/clang --lean "$LEAN" --scratch "$SCRATCH"
"$PY" -B -I "$p/replay.py" "$@" > "$SCRATCH/first.json"
"$PY" -B -I "$p/replay.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/again.json"
cmp "$SCRATCH/first.json" "$SCRATCH/again.json"
"$PY" -B -I "$p/test_remainder.py" -v
```

With identical tool and helper bytes use `--verify "$p/local.json"` to
recheck the archive. Rebuilding the helper at another path can change
its digest. A different image requires fresh layout review. A stale
receipt fails with exit 2 and empty stdout. [Mutation tests](test_remainder.py)
alter graph, emitted C, instruction, linkage, status and receipt bytes.
Modified executables are never launched.
