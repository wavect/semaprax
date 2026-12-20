# Collection prompt replay

`check.py --compiler /absolute/semaprax --kodo /absolute/kodo-clone` reads the
pinned task prompts from the parent helper's exact Git revision. It executes
actual SEMAPRAX Vec algorithms on the prompt vectors and additional boundary
vectors. The Python oracle checks scalar results and every element of returned
vectors. A separate generated invocation checks each result vector's length.
The report binds task bytes, source fixture bytes and the compiler executable.

Inputs are bounded to 32 items in the harness. `binary_search` assumes sorted
input. The checked source uses the compiler's ordinary Vec bounds and arithmetic
checks. The report does not imply a source-level proof of sortedness or a
matched Kōdo execution. The interpreter is the measured SEMAPRAX lane.

Run `SPX=/absolute/semaprax python3 -I -B -m unittest discover -s .` here.
The extra vectors include duplicate keys, a singleton, negative elements,
empty inputs where admitted and unequal lengths. Binary search uses the
first matching position. Merge assumes both inputs are sorted. Each
fixture has a fixed example for standalone use. The harness replaces only
the main declaration for each observation.

Sort and merge check `vec_len<i64>(result)` directly in `ensures`.
Sort receives the original input length as a checked parameter because
the body consumes the input. Merge retains two borrowed inputs. The
negative test adds one to each expected length and requires a postcondition
failure, `semaprax.contract.v1` code 2, with no printed result.

The [previous helper versions](https://github.com/wavect/semaprax/tree/eee046f0521b79798385a8c7108961fbb300d672/benchmarks/cross-language-v1/kodo/collections_spx)
remain available with their original receipts. From the parent directory,
`python3 -I -B measure_lengths.py --kodo "$KODO"` reads those exact Git
blobs, the [first direct-contract fixtures](https://github.com/wavect/semaprax/tree/a1ee6fd9634097d0e059d68fa70eae22deb1c263/benchmarks/cross-language-v1/kodo/collections_spx)
and both pinned Kōdo solutions. It requires both commits in local history and the two pinned tiktoken 0.12.0
vocabularies. [Source costs](../local-lengths.json) include complete
files, including each language's own example entrypoint.

## Shorter inputs

Nine entrypoints now use `vec_of<i64>`, including the generated harness
when the input is empty. The running maximum takes two scalars and serves
as the unchanged control. The graph check verifies typed constructor
metadata in the canonical example. The replay still checks scalar results,
vector lengths and individual elements.

From the parent directory, `python3 -I -B measure_drivers.py --kodo "$KODO"`
reconstructs each old builder from the same first input, checks the entire
previous and current source, and counts all ten files with tiktoken 0.12.0.
The [measurements](../local-drivers.json) include the original Kōdo files,
whose mains run different numbers of examples. Use the
[matched replay](../NATIVE.md#shared-collection-inputs) for one observation
per input.
