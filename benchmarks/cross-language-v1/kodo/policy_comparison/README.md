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

## Whole-module control

[Six live comparisons](local-module.json) repeat the five controls and add
disconnected mutually recursive `ping` and `pong` functions. `ping` has no
contract. A root-only review passes both this case and the isolated `spare`
case. SEMAPRAX `--module` and Kōdo `all_present` fail both, naming the
missing function. All three fail the reachable missing clause. All three
accept requires-only, literal and identity controls. Presence alone says
nothing about the strength or truth of the predicate.

From the repository root, with the same trusted toolchain, offline tokenizer
cache and private scratch directory as the paired runs, execute

```sh
python3 -I -B benchmarks/cross-language-v1/kodo/policy_comparison/module.py \
  --compiler "$SPX" --kodoc "$KODOC" --z3-library "$Z3_DYLIB"
```

The six full Kōdo JSON responses total 1,697 tokens on either vocabulary.
SEMAPRAX reachable responses total 2,568/2,602 and module responses
4,024/4,097 (cl100k_base/o200k_base). The 512-byte brief requests total
566/565 and 692/691 response tokens respectively. Brief responses preserve
the decision and bind the full report. Request full evidence for individual
paths, bodies or clauses. These are local response sizes, with different
payloads and no claim about model accuracy or solver performance.
