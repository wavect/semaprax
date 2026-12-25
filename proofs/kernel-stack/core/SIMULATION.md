# From an expression to decoded instructions

[`Bridge.program_sound`](Certified.lean) asks for three premises.

1. The bytes decode, each source function is related to its decoded
   function, and the export resets depth and calls the selected entry.
2. That entry takes no arguments and returns a signed integer.
3. Its source call has a finite [evaluation](../Eval.lean) derivation.

The conclusion provides **one observation** and a sufficient nesting
budget. For every larger budget and every incoming 32-bit depth, the
independent [interpreter](Machine.lean) returns that observation. It is
the source integer at depth zero, the matching arithmetic or contract exception,
or a depth exception at 257 ending with the guard callback and tag 18.
No runtime trace, expected output or concrete fuel is an input to
this theorem.

## The structural premise

[Layout](Layout.lean) relates expressions to lists of decoded instructions.
The indices track the source program, declared slot lanes, live binding
locations, result type and instruction list. The argument relation
`Pack` requires parameters in declaration order. It concatenates the
argument code in evaluation order. Both arms of every branch need
evidence. The proof of a call checks the callee lookup and argument
types without unfolding its body. `Demands` relates the clauses of a contract to
their instructions. The locals of a function follow the order preconditions,
body, postconditions.

[Table](Table.lean) lifts a pointwise alignment of function lists to
indexed lookups. The [witness generator](witness.py) builds Lean
constructor terms directly from the reified program. Lean infers the
instructions from these constructors. A separate equality requires
that decoding the **original file** gives those very bodies, declaration
lanes, frame guards and export wrapper. A bad generator can prevent a
proof from being built. It cannot certify a mismatched instruction
solely by supplying the expected runtime output.

## Why the steps compose

- [Relation](Relation.lean) describes a frame with typed live slots
  and depth at most 256. A successful expression preserves this frame
  and pushes its result above the entire existing operand stack.
  The scratch slots and import history may change.
- [Compose](Compose.lean) joins runs by choosing a common sufficient
  nesting bound. A fault prevents execution of the remaining suffix.
- [Primitives](Primitives.lean) covers signed values that fit in 64 bits,
  comparison opcodes and Boolean words. It uses the checked import
  specification and propagates the actual arithmetic status.
- [BlockRuns](BlockRuns.lean) does the same for the inline arithmetic of a
  plain build. Its scratch locals are disjoint from the live bindings.
- [Scope](Scope.lean) isolates conditional arms and proves that a
  write to a fresh slot preserves live outer bindings. The physical
  contents of a dead slot need not be restored.
- [Call](Call.lean) reverses the consumed operands into declaration
  order, allocates typed zero locals, runs the actual guard and restores
  the caller's stack. A normal return uses the reserved result slot
  and decrements depth. A throwing path skips that epilogue.
- [Simulation](Simulation.lean) proceeds by mutual induction on
  evaluation and argument evaluation. A recursive call can use the
  body induction hypothesis because the derivation is finite.
  [Export](Export.lean) applies that result after the wrapper's reset.

## Excluding depth exceptions without a trace

The [source check](Budget.lean) reads every function's `callTargets`
from its translation into Kernel-0, which includes the clauses. For every edge from `i` to `j` it requires
`rank[j] < rank[i]`. Missing targets, wrong table lengths and entry
ranks of 256 or more fail. The [generator](ranks.py) proposes the
longest downward path length for each function, starting at zero
for leaves. A caller of two leaves still needs only one more frame
than a leaf.

[Stable](DepthSpec.lean) gives each operation sequence a required
amount of room above the incoming depth. [Sequencing and branches](Stable.lean)
preserve the current depth on normal exit. [An internal call](StableCall.lean)
needs one more frame than its body. A typed frame executes the
increment, the body, the result store, the decrement and the reload.
The call proof rules out the depth exception at each stage.

[Ranked simulation](Ranked.lean) inducts on the rank and the structural
layout. This proves safety. A malformed execution returning no result
would satisfy that invariant alone. The result-existence theorem
`program_sound` supplies an actual observation. At a shared sufficient
budget its depth exception alternative contradicts safety.

## Constructing the image

The first route takes a proposed layout from Python. The second runs
entirely in Lean, starting from the same indexed source table.

1. [Admission](Admission.lean) is equivalent to whole-table typing,
   [representable literals](Domain.lean) everywhere and an integer entry
   with no parameters. Even a skipped call must name a real function
   with the correct arguments. Admission alone allows recursion.
2. [Allocation](Allocate.lean) starts after the parameters and return
   slot. An initializer gets its own locals before the new binding.
   Each sibling starts after every local allocated by the previous
   sibling. The two arms therefore use disjoint storage despite taking
   mutually exclusive paths. [Selection](Selection.lean) proves that
   the cursor, types and instructions satisfy the structural relation.
3. [Build](Build.lean) maps functions in declaration order. It adds
   seven to source call indices to account for the import prefix and
   appends the reset wrapper. Use `buildImage` as the checked entry.
   Internal definitions such as `lower` and `image` assume valid inputs.
4. [Finite evaluation](Finite.lean) uses induction on the call rank
   and then on typing. The function theorem accepts arbitrary typed,
   representable arguments. Either evaluation returns a value of the
   declared type or it stops with the first fault. A false clause is a fault.
5. [Totality](Total.lean) combines the construction, finite evaluation
   and depth bound. The only premises of `Bridge.Build.total` are
   source admission and a checked rank vector. It produces an image,
   a source derivation and small steps, and one matching observation
   for every sufficiently large execution budget and incoming depth.
   `totalFile` transports that result to bytes using decoder equality.
   Exact import traces still come from the separate concrete proof.

## How to read the receipt

The general result admits the resource exception. In the
[version 3 certificate](Certified.lean), an independently checked
successful execution or arithmetic exception rules it out. The proof
compares both runs at the larger of their two sufficient budgets.
Every finite source evaluation must then agree with the recorded
result. [Run the replay](../README.md#run-one-check-at-a-time) to
check the axiom inventory and the observation for each file.
Cases with `ranked: true` also carry `beforeMeasurement`, a theorem
whose proof depends on the source evaluation, structural layout and
checked rank alone. A false flag leaves the ordinary certificate
requirements in place. It makes no prediction of depth failure.

Version 4 adds `built` for every file and `automatic` for each checked
rank. The proof of `built` combines successful source admission and
successful decoding to the constructed image. The separate `generated`
equality requires a present image, so two refusals cannot pass.

The replay runs at most six modules per Lean process to release
reduction caches between groups. Each group includes the same general
proofs and retains the original case indices. The validator checks
the exact theorem inventory for each group, requires identical shared
axiom reports, and records the digest of each actual proof input in
`lean.groups`. A failure in any group withholds the entire receipt.

The image is a Lean instruction model. Its construction does not show
that Rust always emits matching bytes, prove parser or reifier fidelity,
establish termination for arbitrary recursion, decide a minimum safe
fuel, prove the JavaScript runtime or cover memory, ownership, effects
and native targets.
