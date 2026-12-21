# Selector results from complete Wasm files

The [earlier stack replay](STACK.md) proved returns from two function bodies.
It relied on Python to find those bodies. The [module replay](module_replay.py)
also places the entire emitted file in the Lean theorem. The new
[Lean decoder](Module.lean) determines which functions the export reaches.
Python still extracts slices for the earlier proof. To use that proof, Lean
must establish that decoding the whole file produces exactly those slices.

## Accepted module profile

The module must have the Wasm 1 header. The decoder reads lengths as
canonical unsigned LEB128 integers up to 32 bits and rejects truncation,
overflow, redundant high zero groups and trailing bytes. It checks each of
the following sections in order. Other sections are outside the profile.

| Section | Required contents |
| --- | --- |
| Types | Four function types for binary i64, unary i64, i32 failure and nullary i64 |
| Imports | Seven named `env` functions with exact kinds and signature indices |
| Functions | Helper 7 and wrapper 9 take two i64 values and return i64. Private main 8 has no arguments and returns i64. |
| Globals | One mutable i32 initialized to zero |
| Exports | Only the scalar export for `app.select`, bound to function 9 |
| Code | Three length-delimited bodies in declaration order with no leftover payload |

The wrapper and helper feed the existing decoded stack machine. The wrapper
must call index 7. The helper's only permitted import call is in the failure
guard. The proof excludes that path for the admitted wrapper. There is no
start section, indirect call or reachable call to the private main.

## Private entry

The module profile also checks function 8 independently. The [graph
check](private_entry.py) requires a nullary `app.main` whose only expression
calls `app.select` with two i64 literals between 0 and 63. This interval
fits one nonnegative signed LEB128 byte. The decoder in Lean checks the
private function's local declaration, guard, both immediate constants,
direct call to function 7, temporary at local 0, depth restoration and
end marker. The proof checks the decoded arguments against the graph
even when changing one would leave the computed answer unchanged.

The `privateEntry` theorem starts at the private entry with depth zero.
Its call enters the helper with depth one and a separate temporary.
Lean evaluates the decoded helper program and returns the checked graph
answer with depth restored to zero. A [Node probe](observe_entry.mjs)
adds temporary exports for function 8 and global 0 to test copies.
This instrumentation changes the export section alone. The tests expose
the original code, a changed argument and a changed caller status in three
separate copies. None grants access to the private entry of a deployed file.

The [status model](Status.lean) executes the decoded entry instructions
and retains the frame, import index, argument and global depth of the first
taken guard. The import receives only the argument. Frame identification
comes from the model. The `privateStatus` theorem checks every initial
i32 value against the independent graph and the prior result-only evaluator.
Erasing a failure gives the prior evaluator's absent result. An invalid
decode yields no observation in the new model.

| Initial depth as unsigned i32 | Observable outcome | Final depth |
| --- | --- | --- |
| 0 through 254 | Graph result | Initial depth |
| 255 | Helper calls import 6 with code 18 | 257 |
| 256 through 4,294,967,294 | Caller calls import 6 with code 18 | Initial depth plus one |
| 4,294,967,295 | First increment wraps, graph result returned | Initial depth |

The public wrapper resets depth before use. The private entry requires
instrumentation to observe arbitrary initial depths. The tests run eleven
depths on each copy with both a throwing and a returning host. Every failed
run must report one callback at the expected depth. A returning callback
must be followed by a Wasm trap. Changing only the caller's code to 19
leaves the helper failure at 18. Both decoders reject the changed original
module as evidence for the production profile.

All five recorded sources call `select(4, 9)`. Changing the first
argument to 12 leaves valid Wasm with a different result in every case.
Lean checks each changed result against the Node observation and the
graph evaluator at the changed arguments. The source binding separately
rejects each altered call.

## Translation validation

[Translation.lean](Translation.lean) lowers the independent graph grammar
by structural recursion. It proves preservation for both arguments,
literals and arbitrarily nested selections using six signed or equality
comparisons. The accepted literal range is 0 through 63 even in an unused
arm. This is the precise domain of the [byte proof](ROUNDTRIP.md).

The validator takes a whole module, graph tree and two expected entry
arguments. It decodes the module in Lean and compares the extracted wrapper
and helper to the exact reference encoding. The `validated` theorem derives
the exported result for all arguments and incoming depths, and the private
status and result at every incoming depth. The theorem requires successful
validation. It does not assert that every production program validates.
Changing a comparison or either expected argument invalidates the binding
even when a particular test input has the same answer.

## Checking the original source bytes

[Source.lean](Source.lean) specifies a closed surface grammar. Its two
functions have fixed names, IDs, types, parameter names and whitespace.
The selection expression may nest in either arm. Each comparison operand
is a parameter or a literal. The main body calls the selector with two
decimal literals. All spellings use ASCII.

The default corpus requires `canonical-selector` binding. The proof takes
the raw source file as a list of bytes, independently prints the supplied
graph and arguments inside Lean, and requires exact equality. Its
`sourceResult` theorem combines this equality with the translation
validator's results for the same graph, arguments and Wasm file. An extra
newline, a changed argument and a redundant enclosing condition fail
the relevant equality checks. Lean never evaluates source text as code.

The projection specifies the meaning of this grammar through the graph
evaluator. It is not a proof of the Rust parser, name resolution,
canonical formatter or type checker. The driver still checks all those
inputs with the compiler and checks that the two graph producers agree.

## Evidence and controls

For each of the five exports the generated `returns` theorem starts at
`SelectorModule.run file x y depth`. For all 64-bit arguments and all
initial 32-bit depths it yields the checked graph result and restores
depth to zero. At a concrete solver witness Lean also executes the entire
module after a comparison inversion. The two results must be distinct and
must agree with the recorded Node observations.

Sixteen controls per export exercise the version, section order,
type signature, import name and signature, helper signature, global
mutability, export name and index, code size and body count, helper and
wrapper lengths, a noncanonical section length, truncation and a trailing
section. Eleven more change the entry size, local type, guard comparison,
limit and status, constant type, call target, local store, decrement, local
load and end marker. Both Python and Lean must refuse extraction even
for edits that preserve Wasm validity. The receipt includes the digest
for each control. The decoder also checks the u32
boundary, excessive continuations and truncated vectors in isolation.

## Reproduce

Use the trusted tool paths and private scratch directory from the
[original replay](README.md). Run each command separately.

```sh
"$PY" -I -B proofs/wasm-select/test_private_entry.py
"$PY" -I -B proofs/wasm-select/module_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" > "$SCRATCH/module.json"
"$PY" -I -B proofs/wasm-select/module_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" --verify "$SCRATCH/module.json"
```

The [recorded run](module.json) uses `semaprax.wasm-selector-module.v3`
and binds the fresh artifacts, controls,
proof source, tool hashes and axiom inventory. Four files were 301 bytes
and one was 312 bytes. Each of the five cases checks five module theorems.
Their inventories list only
`propext`, `Classical.choice` and `Quot.sound`. The higher Lean recursion
and heartbeat limits apply only inside the generated namespaces for
the complete file literals. They allow kernel reduction to traverse the
byte lists. The default corpus must match
the source, graph, reified AST and module digests in [stack.json](stack.json).
An explicit `--source` selects custom inputs. The default for custom
inputs is `graph-only`, which retains the translation and status proofs.
Add `--bind-source` to require the exact source projection for each custom
input, with a 16 KiB admission bound. The changed first argument flips bit 3.
For custom inputs it may produce the original answer. Exact receipt verification requires identical
inputs and tools.

Python remains responsible for recording file bytes faithfully, hashing
artifacts and translating the graph into Lean. The modeled instruction and
ABI semantics, Lean and its reported axioms, runtime engine and host remain
trusted. These checks cover one constrained export profile. They supply
neither general Wasm validation nor a theorem about the production compiler
on arbitrary programs.
