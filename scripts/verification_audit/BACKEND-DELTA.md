# Verify a repair across revisions and backends

A candidate may pass its own tests simply because it no longer accepts
the failing input. [backend_delta.py](backend_delta.py) runs the old
and new inputs on **both** versions. For each call it compares the direct
interpreter result with the results from a checked entry wrapper on the
interpreter, native executable and Core Wasm.

## Run a two-value example

Use trusted local tools, trusted standalone providers without a main
function, and an existing private scratch directory on a stable filesystem.
The [execution assumptions](BACKENDS.md) and [scalar provider
restrictions](MATRIX.md#scope-of-the-experiment) apply. Both providers
must define the same persistent function ID with one to eight by-value
scalar arguments, identical ordered parameter names and types, the same
scalar return type and a postcondition.

Save this as `before.spx` in the scratch directory.

```spx
module sample;

@id("sample.edge")
fn edge(x: i64) -> i64
    requires x >= 0
    requires x <= 1
    ensures result == x
{
    if x == 1 { x + 1 } else { x }
}
```

Set `SPX`, `CLANG`, `NODE` and `SCRATCH` to absolute paths. From the
repository root, create a fresh candidate and report. Run each audit
separately.

```sh
tool=scripts/verification_audit/backend_delta.py
old="$SCRATCH/before.spx"
new="$SCRATCH/after.spx"
sed 's/x + 1/x/' "$old" > "$new"
set -- --compiler "$SPX" --before "$old" --after "$new" \
  --scratch "$SCRATCH" --clang "$CLANG" --node "$NODE" \
  --function sample.edge --max-cases 2 --strict
python3 -I -B "$tool" "$@" > "$SCRATCH/review.json"
python3 -I -B "$tool" "$@" --verify "$SCRATCH/review.json" --max-bytes 2048
```

| Change to the original | At input 1 | Decision |
| --- | --- | --- |
| Return `x` | Returns 1 and satisfies the old postcondition | `repaired` |
| Lower the upper bound to 0 | Rejects before entering the body | `masked_failure` |
| Allow `result >= x` | Returns 2 and violates the old postcondition | `original_violation` |

For a different experiment, use the repaired body in **both** providers
and relax only the new postcondition to `result >= x`. Add
`--challenge-results 24` to the audit. Both real calls return the same
values on both revisions. The graph evaluator finds a result newly
permitted by the edited contract and reports `weakened`. Such examples
carry an `alternate` field. They are hypothetical substitutions and do
not increase the number of backend observations. An incomplete challenge
schedule prevents strict success.

## Selecting and checking calls

- The [direct review](BOUNDARY-DELTA.md) runs on private copies with an
  inert entry. Its `--strength` (2 through 4, default 2), `--midpoints`
  and `--challenge-results` (1 through 4096) options apply. The default
  performs no alternate-result challenges. Checks of apparent repairs
  against the original postconditions always run.
- `--max-cases` (1 through 16, default 4) limits each boundary plan.
  Additional guided witnesses can bring the combined schedule to
  `2 × (max_cases + 3)` distinct rows. Each row makes two wrapper
  observations, each of which can build and execute two artifacts.
- Each wrapper must agree with the corresponding direct call on the
  signed return or contract phase. Boolean returns use 1 and 0.
  Only the direct interpreter identifies the exact failing clause.
  Missing or unsupported observations and unmodeled runtime failures
  prevent success. The direct review remains available if a lane fails.
- Passing strict review requires a `preserved` or `repaired` decision,
  complete enumeration within the case budget for both inferred
  products, every enumerated tuple present in the joint schedule and
  matching observations throughout. A sampled review can identify a
  regression. It cannot certify preservation or repair.

## Evidence and exits

`semaprax.backend-delta.v1` binds both provider digests, the wrapped
direct comparison, tool identities, per-call graphs and observations.
The full report must fit 4 MiB. `--verify` reads an absolute full report
path, independently rebuilds the schedule and outputs, then requires
byte equality before printing anything to stdout. Only the live sources
select inputs. The brief is a projection and cannot serve as a receipt.

`--max-bytes` requests `semaprax.backend-delta-brief.v1`. Its digest
binds the full report. It keeps whole examples in priority order, with
conflicting lanes first, counts omissions and refuses a budget too small
for its header. A disagreement exits 1. Strict mode also exits 1 for
any nonpassing review. Invocation, evidence and budget refusals exit 2.
Other completed reviews exit 0. No result grants authority to write a
source change or establishes general compiler correctness.

The [focused tests](test_backend_delta.py) use explicit `SPX`, `CLANG`
and `NODE` paths for the installed-tool cases.
