# Vera contract evolution trial

[Review and results](../../../docs/VERA-REVIEW.md) · [Local capture](local.json) · [Second capture](replay.json)

This opt-in experiment compares a body verifier with a revision comparison
and sampled interpreter trials. These tools answer different questions.
This is outside the official runnable comparison set and has no aggregate
language score.

## Inputs and trust

The two languages use a one-argument identity function. The three edits
return zero, return zero after replacing the postcondition with true, or
return zero only for an admitted input of zero. SEMAPRAX also needs a
stable module entry point. Its unchanged `main` promises zero and returns
zero. Source sizes include the entire file. Vera `Int` and SEMAPRAX
`i64` have different arithmetic semantics in general. These fixtures
use equality and small constants, without arithmetic.

The local installation used CPython 3.13.13 and the
[official Vera v0.2.11 wheel](https://github.com/aallan/vera/releases/tag/v0.2.11)
with SHA-256 `a10e553cf3ff36a32b47551eedd6c4ed892c07a6122e671ccc0b55f2a861e608`.
Install the verified wheel into a dedicated environment with `lark==1.3.1`,
`z3-solver==5.5.0.0`, `wasmtime==51.0.0` and `tiktoken==0.12.0`. Prepare both
tokenizer vocabularies before running offline. The captures record the Vera
code and metadata hashes, dependency versions and exact compiler and adapter
hashes. The SEMAPRAX compiler includes the
[callback fix](https://github.com/wavect/semaprax/commit/f7ea1a9e0de391579326bc0d359e802043252c6e).
The local Cargo test profile used one build worker, no incremental
compilation or debug info, and 512 codegen units for `semaprax`. Compiler
digests affect the tokenization of responses even when verdicts agree.

## Run locally

Supply the environment's Python, trusted compiler and an existing empty
scratch directory as absolute paths. Execute these separately in an OS
sandbox denying network and user home reads, with writes limited to the
private scratch area. The Python driver does not install an OS sandbox.
Use private SSD paths for scratch, `TMPDIR` and the tokenizer cache.

```sh
D=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/first.json"
"$PYTHON" -I -B "$D/measure.py" --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/second.json"
"$PYTHON" -I -B -m unittest discover -s "$D"
```

Each capture runs two passes of Vera's installed `vera.cli:main` and
SEMAPRAX's [against.py](../../../scripts/graph_review/AGAINST.md). It checks
the verifier's structured counts, obligations and error codes, probes
`verify --against` with both files present, validates the SEMAPRAX witness
and compact receipt binding, then compares observations across passes.
It charges the first pass's exact source and JSON response bytes under
`cl100k_base` and `o200k_base`. The report excludes process startup,
CLI arguments, internal compiler traffic and prompt framing.

Finally [break_body.py](../../../scripts/graph_review/BREAK_BODY.md) starts
from a body returning the parameter under each of two contracts. It checks
each body-only candidate and samples the accepted ones on 0 and 2. The
constant-zero candidate digest must match the corresponding earlier fixture.
The captures include every disposition, the cases and the full receipt
digests. A refused candidate contributes no observed behavior.
