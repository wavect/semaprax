# Measure map entry costs and ordered insertion work

The [collection review](../../../docs/AILANGCORE-COLLECTIONS-REVIEW.md)
interprets the [paired observations](map_pair.json). The separate
[SDK replay](MAPS.md) produces [maps.json](maps.json) and checks released VM
behavior. Run it first when checking the release itself. The paired driver
validates that exact archive before comparing SEMAPRAX answers. Its live
portion executes SEMAPRAX only.

## Replay

From the repository root use a trusted private scratch directory on
macOS arm64, Node 24, Clang and Python 3.13 with tiktoken 0.12.0 and both
encodings cached as in [the earlier study](README.md#inputs). Supply
absolute executable paths. `BASELINE` is the retained SEMAPRAX CLI from
[the preceding commit](https://github.com/wavect/semaprax/commit/fd2877b0c6cceeedece2209c1965f511f0a4db43).
`SPX` is the candidate CLI. Build them in separate private target directories.
The tested executables came from the focused integration-test builds.
The CLI hashes identify the actual executables. A Git revision by itself
does not authenticate a locally built binary.

```sh
t=benchmarks/cross-language-v1/ailangcore
set -- --node "$NODE" --compiler "$SPX" --baseline "$BASELINE" --scratch "$SCRATCH"
"$PY" -B -I "$t/map_pair.py" "$@" > "$SCRATCH/first.json"
"$PY" -B -I "$t/map_pair.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/again.json"
cmp "$SCRATCH/first.json" "$SCRATCH/again.json"
"$PY" -B -I -m unittest discover -s "$t" -p test_map_pair.py -v
```

With identical tools and OS, pass `--verify "$PWD/$t/map_pair.json"` for
a direct replay of the archived bytes. Toolchain changes can change the
hashes. The offline checks require only the checkout, Python and the two
cached tokenizers.

## What the counters measure

[map_pair.py](map_pair.py) writes each source in a fresh directory.
Formatting must preserve its exact bytes and graph. The eight applications
use an answer record so the generated Web package includes the aggregate
runtime needed for String operands. The cost includes the full record,
stable IDs, entry, all updates and the query. These programs neither
import a separate map module nor expose their maps to the host.

[ordered.spx](ordered.spx) builds a signed integer map with distinct keys.
The driver changes the size and key expression for each workload. The
mixed order uses `i * 7919 % n`, a permutation at both selected sizes.
Each run replaces the maximum key, checks a hit and a miss and sums all
keys and values. The native executable and both Node runs must return
the independent expected integer. Interpreter runs cover each 1,000-key
order under the default step budget. A separate 100,000-key caller must
report capacity failure on all three routes.

[map_work.mjs](map_work.mjs) executes the generated package as supplied.
It then loads a private in-memory copy of that JavaScript with counters
inside the update dispatcher and key comparator. It requires the two
results to match and checks the number of writes and lookups. The script
does not change Wasm. Both compilers must emit the same core module
and source graph for each workload. The private observer is coupled to
the emitted host spelling and rejects missing or duplicate markers.

[test_map_pair.py](test_map_pair.py) rebuilds the input permutations with
Python's bisection library and checks comparison counts from the resulting
key ranks. It also checks the receipt digest, full entry costs, runtime
answers, capacity diagnostic and refusal of altered counts. Only the Wasm
JavaScript host is instrumented. No native timing, VM complexity or
comparison count for AiLang is inferred.
