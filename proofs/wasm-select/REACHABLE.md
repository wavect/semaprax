# Lean decoding and stack execution for the reachable wrapper

This separate replay rebuilds each selected scalar export and repeats the
fresh graph, Wasm and Node checks in [README.md](README.md). It extracts
the actual helper and exported wrapper bodies from each module, and generates
Lean assertions containing the complete bytes of both functions. The prior
receipts are neither modified nor substituted for the fresh build.

`Reachable.lean` defines a closed byte-at-a-time decoder for the wrapper and
helper's supported depth and stack instructions. The decoder independently
checks the local declaration header, global and local indices, constants,
unsigned comparison, exact guard block, selected helper call, restoration and
end markers. It also checks the actual expression bytes are in the precise
position between the two instruction sequences. A typed stack interpreter
models the decoded instructions, including the guard's non-returning host-call
path. For every input pair, arbitrary incoming depth global, and arbitrary
expression function, `runDecoded` binds the actual decoded wrapper and helper
instruction lists and executes them. The body step evaluates that function on
the helper's local arguments. Lean proves the wrapper resets depth, enters the
helper, never reaches the guard's failure path, publishes the result and leaves
depth zero. For each fresh artifact the generated theorem additionally proves that
the independently modeled expression result equals its checked graph value.

The expression is a single `body` macro in this stack model. Its exact bytes
are independently bound by `WasmSelect.encode`, which is passed directly to
`runDecoded` as the expected expression bytes. `WasmSelect.evaluate` is passed
as the body function and models the admitted local, constant, signed comparison
and nested conditional semantics. This is not a byte-at-a-time small-step proof for the expression.
The Python module reader supplies the function slices and binds the graph;
Lean checks the bytes within those slices. The manually authored Wasm
instruction semantics, function-index interpretation and the relation between
expression encoding and Wasm execution remain assumptions. No claim is made
about a full Wasm validator, engine, JIT, loader, imported functions or
physical hardware.

Lean must refuse altered global and call indices, reset value, guard operator,
guard threshold, noncanonical immediate and restoration operation. The
underlying replay checks the original modules against the graph on 64
boundary pairs each and distinguishes a comparison mutation in Node.

Separate [Node probes](observe_depth.mjs) add a second export for the
private depth global on test copies. They try eight initial depths,
including i32 limits. The unchanged code returns with depth zero. Changing
the reset value leaves depth one, replacing subtraction with addition
leaves depth two and reversing the guard reaches `spx_contract_fail(18)`
at depth one. The [receipt](reachable.json) distinguishes these four
instrumented modules from the original module by digest.

Use the same existing compiler/helper, Lean 4.34, Node, Python with Z3 and
absolute private external scratch paths described in [README.md](README.md):

```sh
"$LEAN" -j1 proofs/wasm-select/Reachable.lean
"$PY" -I -B proofs/wasm-select/reachable_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" > "$SCRATCH/wasm-reachable.json"
```

The default five inputs must match the source, graph and reified AST
digests in the [earlier receipt](receipt.json). Repeat `--source`
for other admitted canonical sources, and use `--verify /absolute/receipt` to
rebuild and demand identical evidence. The report binds source, graph, module,
helper and wrapper hashes, decoder and proof text, tools and the exact theorem
axiom inventory. Lean's native `bv_decide` evaluation axioms are trusted where
reported. The byte and graph projection bridges, Z3, ABI and host also remain
in the trust boundary. Timeout or unsupported code is a refusal.
