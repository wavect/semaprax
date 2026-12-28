# Executing the scalar Wasm file

[Replay](../README.md#run-one-check-at-a-time) builds one web package per
input. Version 4 of the receipt keeps the module digest, the result, the
final depth and every observed arithmetic import in invocation order.
An event is `[slot, arguments, result]`. The signed integer values are
lossless. A null result marks the throwing import. Slots 0 through 5
are add, subtract, multiply, divide, remainder and negate. Slot 6 takes
18 for the depth limit, 1 for a false `requires` and 2 for a false `ensures`.

The [source compiler](Build.lean) also constructs a complete instruction
image without consulting those events. Every file must decode to its
image, including functions outside the runtime trace. See the
[two proof routes](SIMULATION.md#constructing-the-image).

## From bytes to an observation

1. [Decode](Decode.lean) reads a list of bytes, without access to the
   graph, compiler, expected instructions or result. It checks canonical
   immediates, section and vector lengths, signatures, the seven imports,
   local slots, both arms of conditionals and the complete function
   envelopes. [Wire](Wire.lean) keeps absolute function indices including
   imports. The accepted format is narrower than general WebAssembly.
2. [Machine](Machine.lean) executes those instructions. A function
   gets fresh locals and an empty operand stack. A branch isolates the
   operands below its input. Both share the mutable depth and ordered
   history. A thrown exception or trap stops subsequent instructions.
   [Numeric](Numeric.lean) uses 32- and 64-bit words. Its import lemmas
   cover every input bit pattern and use the same checked arithmetic
   specification as the source model.
3. [Depth](Depth.lean) proves the unsigned comparison after the wrapping
   increment, restoration by the decrement, and the reset prefix for
   every incoming global. [Raw](Raw.lean) lifts reset independence to
   complete files. Equality with `none` is insufficient for admission.
4. [Joint](Joint.lean) requires the earlier [agreement](../Agreement.lean),
   equality of the source and observed status, and a successful decoded
   run producing the exact observation for **every** initial depth.
   The case proofs use ordinary `decide` at zero and the general reset
   lemma. [Fuel](Fuel.lean) proves that increasing the nesting budget
   preserves the entire observation. Fuel counts nested calls and
   branches. A missing result,
   including fuel exhaustion, cannot discharge a case.
5. [Structural simulation](SIMULATION.md) checks the source-to-instruction
   relation for every function. It applies the general expression proof
   to the decoded table and rules out a depth exception for certified files.

## External observations

The [observer](trace.py) checks the shipped JS template against the
module. [Node](trace.mjs) invokes an untouched instance twice. A second
instance exposes the existing depth global through an additional export
in a private copy. It wraps the generated import functions to collect
their arguments and results. Its two ordinary calls and seven calls
with preset depths must agree on the entire trace and on the outcome
from the untouched instance. Calls are capped at 65,536 observed imports
per invocation. Only the original module is submitted to the proof.

The monitor is a differential check. JavaScript, the engine, file access
and the trace collection code are outside Lean. The Lean interpreter is
a handwritten operational model of this profile. These certificates do
not establish conformance of an arbitrary engine or a theorem about all
compiler inputs.

## Focused regressions

With `SPX`, `NODE` and `LEAN` set to absolute executables and `TMPDIR`
on the scratch volume, run each separately from the repository root.

```sh
python3 -I -B proofs/kernel-stack/test_replay.py -v
PATH="$(dirname "$NODE"):$PATH" python3 -I -B proofs/kernel-stack/core/test_trace.py -v
```

The recursion boundary test uses Lean's executable evaluator with fuel
1024 to compare every event against Node. It is separate from the
kernel-checked corpus. The arithmetic certificate refuses a depth
exception even when both implementations agree on it.
