# Linked Darwin arm64 checks for clip and bucket

For the pinned [clip](../../benchmarks/cross-language-v1/thera/cases/clip.spx)
and [bucket](../../benchmarks/cross-language-v1/thera/cases/bucket.spx)
sources, the [recorded run](checked.json) checked two equalities per function
for all 64-bit inputs. The checked graph and the linked probe must each return
the signed minimum of x and y for clip, or 1 below 10, 2 from 10 through 19
and 3 otherwise for bucket.

## Replay

On Darwin arm64, use an absolute private Cargo target directory, a scratch
directory, Lean 4.34 and Python with z3-solver (the run records Z3's version). From
the checkout root, with local dependencies already available, run serially

```sh
cargo build --offline --locked -j 1 -p semaprax --lib
rustc --edition=2021 -L "dependency=$CARGO_TARGET_DIR/debug/deps" \
  --extern "semaprax=$CARGO_TARGET_DIR/debug/libsemaprax.rlib" \
  proofs/darwin-thera/emit.rs -o "$SCRATCH/emit"
"$PY" -I -B proofs/darwin-thera/check.py --lean "$LEAN" --emitter "$SCRATCH/emit" --scratch "$SCRATCH"
```

[emit.rs](emit.rs) parses and verifies canonical source, validates resolved
HIR, then writes the semantic graph and unchanged production C output.
[driver.c](driver.c) includes that C under a renamed entry point. The probe
initializes a fresh context and traps on failed status or unbalanced depth.
Clang at `-std=c11 -O2` inlined the generated call into a leaf function in
each recorded binary. The probe is an additional entry point in a test
executable. Its calling context differs from arbitrary generated callers.

[check.py](check.py) uses `nm` symbol addresses and the executable Mach-O
section mapping to read little-endian words from the linked file. It
decodes a bounded sequence of CMP, MOVZ, CSEL and CSINC instructions ending
in RET X30. In particular, bucket's unsigned condition for the first
comparison must compose with a signed condition for the second. Treating
both comparisons as signed can hide a decoder error. Unknown instructions,
uninitialized inputs, unsupported layouts and inconclusive solver results
refuse certification. The two arguments are arbitrary X0 and X1 bit vectors,
with a valid return address in X30. The modeled observable is X0 at return.
No admitted instruction accesses memory or changes SP or a saved register.

[Select.lean](Select.lean) independently models the two exact instruction
templates using subtraction, overflow and the 65th bit of the addition
that implements subtraction. It proves the comparison identities for all
words and the bucket rule for any two nonnegative thresholds. The harness
matches the lists printed by Lean to the extracted words. The mapping of
each template to its flag operations is hand-written. Lean's `bv_decide`
uses native evaluation for certificate checking. The report lists the
theorems' axiom dependencies, including those native checks.

The checker requires an unsatisfiable mismatch against an independent
formula for each graph and binary. Flipping the last select condition must
produce a satisfiable mismatch. Removing the return, inserting an unsupported
instruction or appending another return must fail decoding. Each executable
also runs on the Cartesian product of eight boundary values.

Trust includes the pinned source interpretation, graph and instruction
decoders, the ABI and instruction model, Python, Z3, symbol extraction and
the host loader. The emitter, wrapper and compiler determine the artifact
under test. Compiler or SDK changes may change the code or its digest.
The result makes no general claim about the generated status ABI, failure
and cleanup paths, other binaries, targets or the correctness of the compiler
on every program. [#2528](https://github.com/wavect/semaprax/issues/2528)
tracks that wider obligation.
