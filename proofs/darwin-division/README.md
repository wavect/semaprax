# Checked signed division on Darwin arm64

[This source](division.spx) divides two arbitrary `i64` arguments.
The [local receipt](local.json) binds the canonical source, checked graph,
generated C, private driver, object and linked executable by SHA-256.
The selected function is `lib.division`. The result below applies to one
444-byte linked wrapper in that executable.

| Path | Condition, in order | Observable result |
| --- | --- | --- |
| depth | Unsigned initial call depth ≥ 256 | `semaprax.runtime.v1` code 1 |
| zero | Divisor equals zero | `semaprax.arithmetic.v1` code 4 |
| overflow | Dividend equals −2⁶³ and divisor equals −1 | `semaprax.arithmetic.v1` code 5 |
| minimum | Remaining divisions of −2⁶³ | Signed quotient truncated toward zero |
| ordinary | All remaining inputs | Signed quotient truncated toward zero |

## Source and observations

[emit.rs](emit.rs) parses, verifies, resolves and checks canonical formatting
before running the compiler's ordinary graph and `codegen::emit_c` paths.
[validate.py](validate.py) pins the graph bytes and checks the persistent
function ID, argument order, operand references, result type, division
operator and both normalized failure codes in its cleanup plan. The helper
checks every interpreter envelope against the exact source. The validator
also checks the selected function, revision, argument bindings and outcome.

[driver.c](driver.c) includes the emitted C unchanged, renaming its process
entry with a preprocessor macro. Clang at O2 inlines the declaration named
by the hex encoding of `lib.division` into the uninlined `division_call`
wrapper. The driver invokes that wrapper with a fresh context and four
status slots. It checks restored depth and requires an unchanged sentinel
on failure. It accepts the validator's canonical, in-range decimal arguments.

At initial depth zero, the interpreter and native code agreed with an
independent Python oracle on the Cartesian square of
`{MIN, MIN+1, -7, -3, -1, 0, 1, 3, 7, MAX-1, MAX}`. Of 121 results,
109 returned a quotient, 11 failed on zero and one failed on overflow.
The oracle divides absolute magnitudes with unbounded integer arithmetic
and applies the sign afterward. For example, −7 divided by 3 yields −2.
Another 12 native runs set the initial depth directly to 255, 256 or
2³² − 1 for each of `MIN / -1`, `MIN / 0`, `MIN / 3` and `-7 / 3`.
These exercise the depth boundary and its precedence over both errors.

## Symbolic checks

[Division.lean](Division.lean) proves that the guarded signed bit-vector
division gives the ordered outcomes above, with Lean's `Int.tdiv` on
success. A second theorem relates `Int.tdiv` to the sign and magnitude
oracle. Replay checks the theorem file and both axiom inventories.

[linked.py](linked.py) admits one thin Mach-O layout. It pins the header,
load commands and symbol, string and indirect tables, resolves the wrapper,
main and status push, and checks the imported zero-fill stub and its GOT
address. The unslid interval is `[0x1000004e0, 0x10000069c)`.
The complete wrapper and executable digests are checked before running
the executable.

Z3 checks that exactly one of the five path predicates holds for every
pair of 64-bit operands and every 32-bit starting depth. Each path must
be satisfiable. The minimum case visits one extra comparison on success.
Every branch encountered must have a unique direction under that path's
assumptions. Unknown solver results, repeated PCs, unsupported instructions
and transfers into the four invariant-failure blocks are refused. The
five traces together must cover all 99 instruction addresses before those
blocks. The remaining 12 instructions starting at `0x10000066c` are
unreachable under the runtime contracts below and remain digest-bound.

Each trace ends at `RET X30` with the stack pointer, reserved X18,
X19–X29 and return address restored. Entered frames increment then
restore depth. The depth refusal never changes it. Only successes reach
`SDIV` and publish one quotient, after depth restoration with zero status.
Failures return the fresh token without writing the output. The checks
include the push arguments, schema, domain, code, class, retryability and
the arithmetic detail writes, including the `invalid division` string.

## Assumptions and limits

- The reviewed section mappings and [shared A64 decoder](../darwin-countdown/decode.py),
  [register and stack model](../darwin-countdown/state.py) and
  [runtime helpers](../darwin-countdown/machine.py) correctly describe the
  admitted words. The additional `CMN X2,#1` models only the zero flag
  consumed by the adjacent `B.NE`. The exact `SDIV X8,X1,X2` word uses
  SMT signed division after proving both operands unchanged, divisor
  nonzero and overflow impossible. SMT division by zero differs from A64.
  No claim relies on either result at zero.
- Assume the Darwin arm64 ABI, little-endian access, a conforming loader,
  page-aligned slide and correct dynamic binding. The context, record
  arena, output, stack and image are live, suitably aligned, disjoint
  regions without address wrap or interference. The caller supplies
  sufficient stack for the 96-byte frame and runtime calls. The model
  tracks stack bytes and selected external locations separately. It
  checks context offsets 24, 36 and 80 for entries, length and depth,
  and a record stride of 0x548.
- Assume a valid initialized context with arena space. Status push
  succeeds, copies the supplied status, returns true and writes a nonzero
  one-based token equal to the new length, with fresh detail flag clear.
  It preserves the entries pointer and depth. Imported `bzero` clears
  exactly the requested 1,024 argument bytes. Both calls honor the ABI
  and preserve unrelated memory. The model checks their arguments and
  treats volatile registers as clobbered.
- The model starts at the private wrapper. Startup, argument parsing,
  I/O, runtime bodies, dynamic resolution and arena exhaustion are
  outside the proof. The toolchain, verifier, Lean kernel, Z3, harness
  and correspondence between graph, theorems and instruction semantics
  are trusted. This local experiment establishes no general compiler
  theorem, public native callable ABI or deployment authority.

## Local replay

Use the repository root on Apple silicon. The recorded run used Apple
Clang 21.0.0 (clang-2100.1.1.101), rustc 1.98.0, Python 3.13 with
z3-solver 5.5.0.0 and Lean 4.34.0. Set `PY` and `LEAN` to trusted
absolute executables. Use a private `CARGO_TARGET_DIR` under this checkout's
`target` and an existing private absolute `SCRATCH` directory. The helper
links the matching development library, built with the abort panic
strategy. If necessary, build it first with
`CARGO_PROFILE_DEV_PANIC=abort cargo build --locked -j1 -p semaprax --lib`.
Run the following focused steps individually.

```sh
export TMPDIR="$SCRATCH" LEAN
export HELPER="$SCRATCH/emit"
p="$PWD/proofs/darwin-division"
rustc --edition=2021 -Cpanic=abort \
  --extern semaprax="$CARGO_TARGET_DIR/debug/libsemaprax.rlib" \
  -L dependency="$CARGO_TARGET_DIR/debug/deps" "$p/emit.rs" -o "$HELPER"
set -- --helper "$HELPER" --clang /usr/bin/clang --lean "$LEAN" --scratch "$SCRATCH"
"$PY" -B -I "$p/validate.py" "$@" > "$SCRATCH/first.json"
"$PY" -B -I "$p/validate.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/again.json"
cmp "$SCRATCH/first.json" "$SCRATCH/again.json"
"$PY" -B -I "$p/test_division.py" -v
```

With identical tools and helper bytes, use `--verify "$p/local.json"`
to check the archived run directly. Rebuilding the helper at a different
path or changing tools can change its digest. Different linked bytes
require a new layout review. Replay always rebuilds from the selected
tools. A stale receipt causes exit 2 with no receipt on stdout.
[The tests](test_division.py) alter graph, instruction, data, layout and
receipt bytes. Modified executables are never run.
