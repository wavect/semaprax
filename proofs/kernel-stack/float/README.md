# A binary f64 scalar export

[Machine.lean](Machine.lean) and [Exports.lean](Exports.lean) model an
export with two f64 arguments and one f64 result. The admitted source
has an explicitly identified function with a single binary operation
on both parameters in either order and a separate explicitly identified integer
`main` returning a nonnegative literal. They may occur in either order.
The module name, identities, function name and parameter names vary.
The rendered source must match the complete canonical bytes.

| Source operator | Lean operation | Core Wasm instruction | Opcode |
| --- | --- | --- | --- |
| `+` | `.add` | `f64.add` | `0xa0` |
| `-` | `.sub` | `f64.sub` | `0xa1` |
| `*` | `.mul` | `f64.mul` | `0xa2` |
| `/` | `.div` | `f64.div` | `0xa3` |

The [checker](../codec/floating.py) maps a proposed graph operator to one
of four fixed Lean constructors. Lean independently checks the spelling,
both parameter reads and the exact instruction, even for addition and
multiplication. It does not reorder operands or simplify the expression.
The [Floating regressions](../codec/test_certificate.py) exercise each
instruction in both orders. Replacing the operation with another allowed
opcode and refreshing the receipt digest must still fail.

`Projected.certifies` relates the wrapper's output bits to the selected
engine operation for every input pair and prior depth. The depth writes
are 0, 1, 0. No host call is reached. `Projected.conditional` transfers
a supplied law for the selected opcode. The IEEE 754 behavior of each
engine operation is an explicit assumption. This includes exact results
for non-NaNs, including signed zeros, infinities and subnormals, and the
permitted WebAssembly NaN choices for this call. For instance, dividing
a positive finite nonzero value by negative zero returns negative infinity.
Zero divided by zero yields a NaN. Neither calls an integer failure import.
The [NaN rules below](#what-to-check-in-the-fixed-witness) apply to all
four operations. The checker makes no cross-engine NaN payload claim.

`F64Difference.Projected.select` uses the real [scalar scanner](../codec/Entries.lean).
The module must have just one export, named by the lowercase hexadecimal
bytes of the selected identity after `spx_scalar_`. Its wrapper and the
distinct worker it calls must both be defined functions with the two-f64
signature. The call index must fit in one unsigned LEB byte. The wrapper
has no locals beyond its parameters. The worker has one extra f64 local.
The checker compares their code to the required instructions and the
machine runs the actual body slices. No offset or digest of a captured
file is used in this path. Nothing is proved about the other bodies or
their agreement with the source of `main`.

The two general files follow the scalar checker library through
`codec/Entries.lean` in the same Lean compilation unit. To include the
regressions, append [Difference.lean](Difference.lean) and
[Examples.lean](Examples.lean) in that order. Keep the two regression
files outside the checker. A per-file proof needs the actual source bytes,
module bytes and export-name bytes. The axiom inventories for
`Projected.agrees`, `Projected.conditional` and `Projected.certifies`
are separate from the per-file theorem inventory.

## Checking a fresh receipt

From this directory, choose a fresh output directory and absolute paths
to the compiler, Lean 4.34.0 and an existing scratch directory.

```sh
"$SPX" build projected.spx --target wasm --certify --export geometry.shift -o "$OUT"
python3 -I -B ../codec/certificate.py --source projected.spx \
  --module "$OUT/app.wasm" --receipt "$OUT/app.wasm.receipt.json" \
  --lean "$LEAN" --scratch "$SCRATCH" --replay "$LEANCHECKER"
```

[projected.spx](projected.spx) puts `main` first, changes the module and
export identities and subtracts the first parameter from the second. The
build receipt marks the export `uncertified`. The independent checker uses
the receipt only to propose the operator, operands, names and declarations. The Lean
theorem binds the actual source, module and symbol before the checker can
report a certified result.

## Original capture

[Difference.lean](Difference.lean) is a standalone witness for
[difference.spx](difference.spx), part of [#3067](https://github.com/wavect/semaprax/issues/3067).
At the recorded revision the receipt says `uncertified` because
`app.diff` uses a type outside that revision’s proof profile.

The compiler at `1339664d64dd40893f6596de3a5f2ce5b24d347b` produced the
291 bytes recorded as `sample`. The SHA-256 of that file is
`c49333ecde961ef6365f529c4a064392602c5b9ff068e74140f94e04c1f78b3d`.
The digest identifies the capture. The Lean check compares **every byte**
against the separately described file, including the complete source
spelling, the seven host imports, function signatures, the one depth
global and all bodies. The module declares no memory or start function.
Its only export, `spx_scalar_6170702e64696666`, names function 9. Both that
wrapper and worker 7 take two f64 values and return one f64. The unrelated
function 8 is the source's integer `main`.

From this directory, use the compiler at the recorded revision and an empty
external scratch directory to reproduce the capture. The file names match
the recorded invocation.

```sh
cp difference.spx "$SCRATCH/case.spx"
(cd "$SCRATCH" && "$SPX" build case.spx -o web --target wasm --certify --export app.diff)
shasum -a 256 "$SCRATCH/web/app.wasm"
cat Machine.lean Difference.lean > "$SCRATCH/FixedExample.lean"
lean -j1 "$SCRATCH/FixedExample.lean"
```

The Lean command checks the embedded bytes independently of a fresh build.
The witness recognizes one complete source and image. It cannot certify
an arbitrary pair of inputs, validate the receipt graph or establish the
correctness of the Rust compiler. A changed build needs a new comparison.

## What to check in the fixed witness

* `captured` checks the exact source and module. Changing subtraction to
  addition, swapping local reads, changing the signature, export index,
  depth reset or call target, and adding a space to the source all have
  explicit negative examples.
* `agrees` and `captured_run` quantify over the two input bit patterns and
  every previous i32 depth. The partial machine reads the actual code
  slices, starting at offsets 280 and 201, after the checked declarations
  of zero and one locals respectively. Global writes go from reset to
  admitted frame to restored depth, `0, 1, 0`. The stack must contain one
  floating result. The guarded call of the failure import has no successful
  step. Reaching it would contradict the claimed successful execution.
* `conditional` takes the engine's subtraction law as a hypothesis.
  The source meaning of this one spelling applies the operation to
  `x` and `y` in order. The target pops the right operand first. A proof
  of IEEE arithmetic, general source parsing, general module validation
  and a refinement proof for an external engine are all outside the model.
  The four printed axiom lists expose kernel dependencies. They do not
  discharge the engine hypothesis.

Each call uses one selected result for one subtraction. No rounding,
payload or sign is chosen by Lean. To transfer an IEEE result claim, the
supplied specification must require the correct non-NaN result bits
including signed zeros, infinities and subnormals. For NaNs it must admit
the choices allowed by [Core Wasm NaN propagation](https://webassembly.github.io/spec/core/exec/numerics.html#aux-nans).
Ordinary arithmetic can vary the NaN sign. The payload is canonical if
there are no NaN operands or all NaN operands are canonical. Otherwise
an arithmetic NaN payload may be chosen. Two independent executions need
not choose the same NaN bits. The theorem concerns raw Core Wasm values
and makes no claim about a JavaScript conversion or another backend.
