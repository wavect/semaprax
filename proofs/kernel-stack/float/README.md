# A fixed f64 subtraction export

[Difference.lean](Difference.lean) is a standalone witness for
[difference.spx](difference.spx), part of [#3067](https://github.com/wavect/semaprax/issues/3067).
The shipped checker does not load it. The receipt for this sample says
`uncertified` because `app.diff` uses a type outside its profile.

## Evidence and scope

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
lean -j1 Difference.lean
```

The Lean command checks the embedded bytes independently of a fresh build.
The witness recognizes one complete source and image. It cannot certify
an arbitrary pair of inputs, validate the receipt graph or establish the
correctness of the Rust compiler. A changed build needs a new comparison.

## What to check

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
