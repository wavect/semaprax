# Kōdo vericoding comparison

The [eighth review](../../../docs/KODO-EIGHTH-REVIEW.md) covers
[batched native runs](batched_native/README.md),
[matched mutation trials](mutation_comparison/README.md) and
[SEMAPRAX cursor response costs](site_cost/README.md).

The [native replay](NATIVE.md) executes both toolchains. See the [second review](../../../docs/KODO-SECOND-REVIEW.md) for all 20 tasks, [collection fixtures](collections_spx/README.md) for v011–020 and the [source packet](SOURCE-PACKET.md) for exact transport.

See the [third review](../../../docs/KODO-THIRD-REVIEW.md) for
[seeded property comparisons](property_comparison/README.md) and direct
result-length contracts. The current `local-check`, `local-collections`,
`local-audit` and `local-native-prompts` receipts use the updated SEMAPRAX
compiler. The [preceding snapshot](https://github.com/wavect/semaprax/tree/eee046f0521b79798385a8c7108961fbb300d672/benchmarks/cross-language-v1/kodo)
retains the original four receipts and helper fixtures. Other prior measurements
retain their original executable identities.

## Scalar interpreter fixtures

These independently written SEMAPRAX fixtures target the first ten
[Kōdo tasks](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/tasks).
The scalar scripts below use Python 3.11+ and read pinned Git blobs. No upstream
compiler, runtime or script is loaded. Supply absolute paths to a trusted
SEMAPRAX binary and a checkout containing the pinned objects.

```sh
cd benchmarks/cross-language-v1/kodo
python3 -I -B verify.py --compiler "$SPX" --kodo "$KODO"
python3 -I -B refusals.py --compiler "$SPX"
python3 -I -B -m unittest discover -s . -p 'test_*.py'
```

`verify.py` checks canonical formatting, task identity, prompt calls and
expected outputs, the required checked clause phases, and the initial
entrypoint. Each subsequent case changes only the entrypoint expression in
a temporary copy. SEMAPRAX returns one i64 per invocation. Kōdo includes
module metadata and prints several examples from one entrypoint. The
additional vectors come after each task's original calls in `cases.json`.
`refusals.py` requires exit 1, empty stdout and the exact precondition failure
for each invalid call. The `local-*.json` files record one local compiler build.
Binary identity and resulting review digests can differ across builds.

The comparison uses checked i64 arithmetic. Absolute value excludes MIN,
addition requires a representable sum, division excludes zero and MIN / -1.
Factorial stays in 0–12 as specified. Fibonacci iterates up to 92. Power
admits bases 0–10 and exponents 0–18. Square root admits all nonnegative i64 values. After ten Newton steps it
continues decreasing while the estimate is above the floor. The contract
checks both floor inequalities by division, avoiding a square that could
overflow at the upper boundary.
These ranges and algorithms are material differences when comparing costs.
The calls are execution samples. Neither a passing vector nor a nonempty
clause list proves a function correct for its full input domain.

## Token replay

With tiktoken 0.12.0 and both vocabularies cached locally, run
`python3 -I -B measure.py --compiler "$SPX" --kodo "$KODO"` from this
directory. The script reuses the repository's offline tokenizer pins,
checks the function inventory and refuses truncation. It reads upstream
objects from the specified commit, ignoring checkout edits. Each token
count includes the exact bytes hashed in the receipt, including final LF.

Complete-file totals include each language's different entrypoint and module
metadata. Algorithm slices start with the SEMAPRAX ID or the first indented
Kōdo function line. They end after the closing brace and LF, retain original
whitespace and contracts and exclude both entrypoints. These slices compare
the submitted solutions, including different algorithm choices and
preconditions. They do not measure intrinsic syntax cost. Graph and review
wire counts cover SEMAPRAX only. Responses exclude model prompts and
requests. The SHA-256 values bind a specific local run.

The v2 token receipt counts [packed review](../../../scripts/graph_review/README.md#packed-review)
as a separate wire and records [the format key](packed-key.txt) once outside
the response totals. The regression check includes that key once per batch
of ten. For isolated requests add it for each fresh context. Both brief
formats must include all reachable functions and fit 512 bytes each. A
shorter report is useful for triage only. Reading or modifying the algorithm
still requires the omitted source or graph.

## Collection input costs and native output

The [fourth review](../../../docs/KODO-FOURTH-REVIEW.md) compares
[typed drivers](local-drivers.json), [shared native inputs](local-collection-pairs.json)
and [matched single observations](local-matched.json). The
[previous snapshot](https://github.com/wavect/semaprax/tree/a1ee6fd9634097d0e059d68fa70eae22deb1c263/benchmarks/cross-language-v1/kodo)
retains the direct length contracts with the longer drivers. The current
interpreter, audit and native prompt receipts use the typed drivers.
The [property comparison](property_comparison/README.md) includes measured
JUnit output and replay controls.

## Coverage and repeated inputs

The [fifth review](../../../docs/KODO-FIFTH-REVIEW.md) links the
[contract policy controls](policy_comparison/README.md),
[explicit range comparison](property_comparison/TARGETED.md) and
[lossless driver batches](DRIVER-DELTA.md). The last experiment checks
reconstructed source against the original native observations.

## Whole-module audit, regression replay and native rematch

The [sixth review](../../../docs/KODO-SIXTH-REVIEW.md) compares
[reachable and module-wide coverage](policy_comparison/README.md#whole-module-control),
[test scaffolding and executed regressions](property_comparison/README.md#test-scaffolding-and-executed-replay)
and [40 rebuilt program pairs](collection_alternatives/README.md). Historical
fixtures and measurements retain their original identities.

## Native programs across all twenty tasks

See the [seventh review](../../../docs/KODO-SEVENTH-REVIEW.md) for all
80 matched native pairs, [boundary and source checks](scalar_alternatives/README.md)
and [test filtering versus call impact](impact_comparison/README.md).
