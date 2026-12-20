# Contract presence and reachable coverage

The [five paired controls](local.json) compare Kōdo's module-wide
`audit --contracts runtime --policy contracts=all_present --json` with
[SEMAPRAX coverage](../../../../scripts/graph_review/README.md#contract-coverage)
from `app.main`. Each driver has a postcondition. The identity function
has no clause, only a precondition, a literal postcondition or a return-value
check. A fifth case adds an unreachable function without contracts.

Use an isolated temporary directory and trusted absolute paths to the same
local tools as [native replay](../NATIVE.md). Run from here with tiktoken
0.12.0 and its pinned vocabulary files already cached.

```sh
python3 -I -B run.py --compiler "$SPX" --kodoc "$KODOC" --z3-library "$Z3_DYLIB"
```

The runner generates each source from `sources` and checks the tools, source
bytes, exact set of functions, policy outcomes, violations and process exits.
For each SEMAPRAX policy it also replays the full receipt with a 512-byte
display budget and checks the complete finding list in these small examples.
Costs cover stdout as emitted, including whitespace. Kōdo returns formatted
JSON with confidence metadata. The SEMAPRAX summary leaves out checked tree
digests and unchanged declarations. These reports serve different purposes.

The selected Kōdo binary and library hashes identify local artifacts. The
upstream commit is the source pin used to build the local binary. Supplying
another binary does not verify its provenance. No generated program is
executed here. This experiment measures reporting behavior, without a solver
or language-wide verification comparison.
