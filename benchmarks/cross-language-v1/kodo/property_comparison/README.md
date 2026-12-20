# Seeded property comparison

Use the trusted artifacts from [native replay](../NATIVE.md) and a disposable
working directory. The Kōdo command compiles and executes code. The witness
example runs a checked SEMAPRAX analysis. Neither is required during ordinary
builds. From the repository root, with the two pinned tiktoken 0.12.0
vocabularies already available locally, run the commands individually.

```sh
cargo build --locked --offline -j1 -p semaprax --example property_witness
dir=benchmarks/cross-language-v1/kodo/property_comparison
python3 -I -B -m unittest discover -s "$dir" -p test_run.py
python3 -I -B "$dir/run.py" --kodoc "$KODOC" --runtime "$RUNTIME" \
  --z3-library "$Z3_LIBRARY" --witness "$WITNESS" --tokens
```

Use absolute paths to `kodoc`, `libkodo_runtime.a`, the dynamic Z3 library
and `debug/examples/property_witness` in the selected Cargo target. On macOS
the harness selects Command Line Tools and their SDK to avoid implicit SDK
lookup in an isolated runner. The local observation used a separate OS sandbox
with no network access, no home access and writes confined to scratch space.
The Python harness itself does not install a sandbox. Its subprocess output
limit checks captured streams after exit. Only run trusted tools and fixtures.
Omit `--tokens` to skip token counting.

The [local receipt](local.json) records the artifact and fixture hashes,
outcomes and per-stream costs of one invocation. The bundled comparison
uses 16 as the sample limit and 42 as the seed. Kōdo generates integers in
[0, 1000]. SEMAPRAX checks its boundary lattice first and stops on a failure.
Do not infer identical inputs, detection rates, execution speeds or general
correctness. Both Kōdo invocations must agree exactly. Every SEMAPRAX report
must replay byte-for-byte, including when `--strict` changes the exit code.
A mismatched failure message, compile refusal, or nonmatching returned value
invalidates the comparison.

The Kōdo outputs are pinned to this build. A later runner that emits JSON or
exits differently needs a separately reviewed parser and baseline. The
[review](../../../../docs/KODO-THIRD-REVIEW.md) describes the source revision,
what was measured and what each response tells the caller.

## JUnit and command status

With the example built and its absolute path in `WITNESS`, run from here
using the pinned tokenizer installation and cache.

```sh
python3 -I -B junit.py --witness "$WITNESS" --tokens
python3 -I -B -m unittest discover -s . -p test_junit.py
```

The [seven local cases](local-junit.json) bind the example executable and
the input and output bytes. The consumer obtains fresh JSON, checks strict
JSON for the same bytes and expected exit, parses a verified XML replay,
then compares the suite identity, observation, status and repeated output.
It rejects altered or stale receipts, XML as evidence and incompatible
display flags. The negative tests also cover duplicate and omitted cases,
malformed XML, DTDs and changed field types. Counts include the final LF.
The [witness guide](../../../../docs/PROPERTY-WITNESS-V1.md#junit-export)
explains how to interpret failures and inconclusive runs.

## Test scaffolding and executed replay

[Local results](local-regression.json) compare Kōdo `generate-tests --stdout`
with the [regression tool](../../../../scripts/graph_review/REGRESSION.md).
Run from the root with the trusted tools and offline tokenizers above.

```sh
python3 -I -B benchmarks/cross-language-v1/kodo/property_comparison/regression_comparison.py \
  --witness "$WITNESS" --compiler "$SPX" --kodoc "$KODOC" --z3-library "$Z3_LIBRARY"
```

The identity implementation subtracts one when `x > 100`. Kōdo generated two
test blocks with two TODOs and no live identity call or assertion in those
blocks. The recognizer checks the exact non-comment lines for this fixture.
It makes no inference about hand-written tests or other Kōdo commands.
The SEMAPRAX witness found and reduced the failing input to 101. The checked
interpreter reproduced a postcondition failure and then returned 101 on the
corrected candidate.

| Response | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Generated Kōdo scaffold | 297 | 66 | 66 |
| Full SEMAPRAX witness | 719 | 234 | 243 |
| Replay of original | 998 | 429 | 434 |
| Replay including candidate | 1,499 | 656 | 665 |

The scaffold is cheaper to transmit. A replay includes identities, arguments
and execution outcomes. These commands produce different kinds of evidence.
