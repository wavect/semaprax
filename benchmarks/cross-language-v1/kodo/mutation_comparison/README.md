# Checked mutation and assertion improvement demo

`measure.py` runs two explicitly authored source suites through
[scripts/graph_review/mutation.py](../../../../scripts/graph_review/MUTATION.md).
Both use a two-branch scalar function and two checked body candidates. The weak
suite asserts only the zero branch: the first candidate is detected and the
other survives. The strong suite adds a second zero-argument postcondition
root covering the other branch. It runs both candidates again and must observe
both contract failures. Both baseline runs must return normally. Candidate
files, root inventories, compiler, graph and interpreter observations are bound
in the full nested receipts. All paths are local and explicit.

```sh
python3 -I -B benchmarks/cross-language-v1/kodo/mutation_comparison/measure.py --compiler "$SPX" > benchmarks/cross-language-v1/kodo/mutation_comparison/local.json
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_mutation.py
```

`SPX` must be an absolute path. The driver creates a private directory under
`target/` on the SSD and removes it afterward. The tool records
detection as an observed compiler-owned contract status from root execution,
not which clause or frame selected it. It reports survivors instead of hiding
them or treating compiler errors as kills. This example does not calculate a
mutation score, prove full adequacy, or claim a cross-language comparison.

The [standalone run](local.json) and the repeated SEMAPRAX section of the
[paired run](local-paired.json) agree byte for byte after canonical encoding.

## Matched live Kōdo tests

Run the paired driver with explicit tool paths and an existing SSD scratch
directory:

```sh
python3 -I -B benchmarks/cross-language-v1/kodo/mutation_comparison/paired.py \
  --scratch "$SSD_TMP" --compiler "$SPX" --kodoc "$KODOC" \
  --runtime "$RUNTIME" --z3-library "$Z3_LIBRARY" > "$SSD_TMP/mutation-paired.json"
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/mutation_comparison -p test_paired.py
```

The driver reruns the SEMAPRAX checked mutation demo, then runs six real Kōdo
programs matching the two branches, mutation variants, inputs, expected values,
and assertion names. It validates each complete test lifecycle, including test
names, pass/fail/skip/todo counts and exact assertion operands. It records
actual Kōdo exit status and stdout/stderr lengths and hashes, source bytes and
identities, tool identities and SEMAPRAX observations. The zero Kōdo exit code
is never interpreted as an assertion pass. Source, tools and fixtures are
checked for drift. Results are observations for this bounded scalar example,
not an assertion that the languages have equivalent semantics in general.
