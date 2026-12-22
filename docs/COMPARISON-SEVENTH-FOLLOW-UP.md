# Cross-project follow-up VII

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous pass](COMPARISON-SIXTH-FOLLOW-UP.md) checked linked Darwin
selection wrappers and added signed radix parsing. This pass tests whether
the graph evidence transfers to Core Wasm, whether numeric output survives
parsing and whether editor clients can recover complete reference sets.
These are local results. No comparative speed or token ranking was measured.

## One graph on two targets · #2689 and #2690

The [Core Wasm replay](../proofs/wasm-select/README.md) compiles five fresh
scalar exports. For each, the source, checked graph and reified AST digests
must match a triple in the [linked Darwin corpus](../proofs/darwin-select/graph-proof.json).
The decoder checks the module layout, export target, depth handling and
typed expression stack. Lean re-encodes each expression and proves equality
between the modeled export result and the checked graph evaluator for
every pair of 64-bit inputs. The expression sizes were 13, 13, 13, 13
and 24 bytes, excluding the fixed wrapper and guard instructions.

The [receipt](../proofs/wasm-select/receipt.json) reproduced byte for byte
on a second fresh build. Node agreed on 320 boundary executions. Each
flipped comparison produced a Z3 counterexample checked by Lean and
reproduced on the original and modified modules in Node. Twenty malformed
module controls were refused. For example, the bucket mutation returned
`2` where the graph and original export returned `1`.

The checked graph, Python decoder and translation into the Lean model,
the wrapper interpretation, ABI and host remain trusted. The earlier
arm64 receipt is prior evidence. This replay does not rerun native code
or prove the whole compiler, JIT, runtime or all source profiles. Those
obligations remain under [#2528](https://github.com/wavect/semaprax/issues/2528).

## Signed integer output · #2691 and #2692

The [numeric comparison](AILANGCORE-NUMERIC-REVIEW.md) motivated a
reusable counterpart to radix parsing. The [signed integer Project](../examples/signed-decimal-project/README.md)
exposes canonical length and indexed ASCII byte functions in bases 2–36.
The caller can measure a buffer before reading bytes, including for the
65-byte signed binary minimum. Keeping the working magnitude nonpositive
avoids negating that minimum. Indexed access repeats division per digit.

The [independent verifier](../examples/signed-decimal-project/verify-format.mjs)
checked 30 cases across interpreter, native and Wasm and 420 total Wasm
cases against JavaScript BigInt spellings. Actual Wasm bytes went back
through the parser. Bad indices, bases and malformed web arguments were
also tested. The existing parser checks passed, including 48 shared decimal
and 164 shared radix cases. Both verifiers checked canonical formatting
and the same Project graph revision. These are finite input sets.

## Complete project references · #2693 and #2694

The [Thera discovery comparison](THERA-DISCOVERY-REVIEW.md) highlighted
closed-file navigation. A checked search could still appear empty beyond
1,024 locations. A [project client](EDITOR-PROJECT-LSP.md) can now request
partial results. The server validates a single snapshot and all frames
before emitting any location. Limits are 64 locations per batch, 32,768
overall and 8 MiB total. Clients omitting the token retain the original limit.

The [live test](../scripts/editor_lsp/test_project_reference_progress.py)
requested one declaration and 1,100 calls in a closed file. The ordinary
result was empty. The progress request returned all 1,101 locations in
18 ordered batches and a final empty response. Separate snapshot tests
covered aliases, open and closed files, UTF-8 and UTF-16, malformed tokens,
stale state, and count and byte limits.

## Local navigation · #2695 and #2696

The [earlier rename study](THERA-PARITY-REVIEW.md) left an asymmetry.
The compiler could preview a parameter rename yet a definition request
on a contract use could miss it. The [read-only operation](EDITOR-LOCAL-RENAME.md#read-only-local-navigation)
now returns one resolved declaration and all uses in the checked standalone
profile. The server checks source identity and spans after ordinary call
navigation misses. Projects and module groups keep their own resolution.

[Live tests](../scripts/editor_lsp/test_local_references.py) checked
contract uses, nested immutable bindings, identical spellings in separate
functions, comments and literals, both position encodings and stale versions.
The compiler refused illegal shadowing and malformed inputs. The adapter
rejected forged receipts. No changes were written to the unsaved document.

## Focused reproduction

Use the private compiler build and absolute scratch paths described in the
[Wasm replay](../proofs/wasm-select/README.md) and [number verifier](../examples/signed-decimal-project/README.md).
With `SPX` and `TMPDIR` exported, run these individually from the repository root.

```sh
python3 -B -m unittest discover -s scripts/editor_lsp -p test_project_reference_progress.py -v
python3 -B -m unittest discover -s scripts/editor_lsp -p test_local_references.py -v
```

Forty editor tests passed across the affected project, navigation, symbol,
relation and rename suites. The offline CLI build, two decoder tests,
exact editor usage comparisons, Rust formatting and Python lint checks
passed. The full quality gate and full Rust integration suites were not run.
