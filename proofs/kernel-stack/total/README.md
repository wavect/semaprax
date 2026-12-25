# When the scalar writer succeeds

[`completeProgram`](Complete.lean) quantifies over the indexed Kernel-0
program, entry, structural fuel and call ranks. Its three inputs are
`admit`, `sufficient` and `Budgeted`. It produces a file, an exact
decode to the constructed image, a finite source evaluation and reduction,
and a matching observation of the file for every incoming depth once
execution fuel is high enough. An arithmetic or contract fault is an observation.
The existential execution threshold is separate from the writer fuel.

[`emits`](Complete.lean) needs only the first two checks. A cyclic call
graph can therefore receive a file proof even when no rank exists.

## Resource contract

[Capacity](Capacity.lean) is a sufficient condition. Failure need not
mean that the writer will refuse. All counts include the reset wrapper.

| Quantity | Condition |
| --- | --- |
| Seven imports plus defined function count | Below 2³² |
| Sum of parameter counts | At most 1,048,576 |
| Parameters plus locals in each function | Below 2³² |
| Instruction count in each function including both nested arms | Strictly below structural fuel |
| [Projected whole file](Bounds.lean) with length prefixes and headers | At most 1,048,576 bytes |

[The decision procedure](Certificate.lean) uses fuel to compute nested
weights and bytes by structural recursion. If traversal runs out of fuel,
the path leading there already consumes the budget. `estimate_sound`
justifies the projection whenever the measured weight is below that
budget. `fits_sound` then proves the original bounds. The kernel checks
each concrete `fits` result with `decide`.

## Why these bounds suffice

1. [Typed operations](Typing.lean) preserve arbitrary operand prefixes.
   [Static checking](Static.lean) handles instruction tails, calls and
   isolated branch stacks. [Byte lengths](Length.lean) supply enough fuel.
2. [Slot separation](Slots.lean) excludes writes to parameters and the
   return slot inside the translated expression. [Payload typing](Payload.lean)
   and [function validation](Acceptance.lean) handle the surrounding frame
   and wrapper. [Static acceptance](All.lean) equates checked body writing
   to ordinary body writing on every admitted table.
3. [Opcode support](Allowed.lean) rules out the projection's fallback
   cases. [Instruction serialization](StreamTotal.lean) and
   [section construction](HeaderTotal.lean) establish successful encoding
   and byte validity. [Image construction](Success.lean) combines them.
4. [Controls](Controls.lean) exercise forbidden local writes, a mismatched
   type, too little fuel, a missing rank and an out-of-range entry.

## Reproduce

From this directory use absolute paths for the pinned tools and a private
scratch directory. Run each command separately.

```sh
python3 -I -B check_total.py --compiler "$SPX" --lean "$LEAN" \
  --scratch "$SCRATCH" --verify receipt.json
python3 -I -B test_total.py -v
```

The [runner](check_total.py) checks the [writer receipt](../codec/receipt.json)
and its inputs, rebuilds every production module and reifies each graph.
For each case it proves the bounds and compares the projection with all
emitted bytes. That comparison independently reduces `compileFile` and
uses `emits`. The general execution theorem uses no comparison premise.
The replay pins the Lean input, checks the declaration inventory and
rejects unexpected axioms, output or input drift. It does not rerun Node
or establish conformance of any external Wasm engine.
