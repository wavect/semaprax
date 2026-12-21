# Compare one scalar function across three backends

The matrix runs a trusted provider with identical arguments in the checked
interpreter, an ordinary native executable and Core Wasm. It builds on the
[single-entry audit](BACKENDS.md) and [guided search](../../docs/PROPERTY-GUIDED-V1.md).
It compares exact signed integer returns and the phase of a contract
failure. A matching failure means the three backends agreed on a failure.
Only complete, successful finite cases with correctly rejected negative
controls pass strict mode.

## Run a small product

Save a provider module as `step.spx` without a `main` declaration.

```spx
module steps;

@id("steps.step")
fn step(x: i64) -> i64
    requires x >= 40001
    requires x <= 40003
    ensures result == x + 1
{
    x + 1
}
```

Set `SPX`, `CLANG`, `NODE` and `SOURCE` to absolute paths for the trusted
tools and source. Use private storage for `SCRATCH` and a fresh path for
`REPORT`. Run from the repository root with Python 3.11 or later.

```sh
tool=scripts/verification_audit/matrix.py
set -- --compiler "$SPX" --clang "$CLANG" --node "$NODE" \
  --source "$SOURCE" --scratch "$SCRATCH" --function steps.step
python3 -I -B "$tool" "$@" --strict > "$REPORT"
python3 -I -B "$tool" "$@" --strict --brief --verify "$REPORT"
```

The example checks 40001, 40002 and 40003. Both adjacent inputs, 40000
and 40004, must fail a precondition. Returning `x` instead produces
a counterexample at 40001 and a postcondition failure on all three
backends. A check against the prior report refuses after this change.

## Scope of the experiment

- The compiler checks a private copy with a temporary `app.main`. Supply
  a stable ID of a persistent, pure, contracted provider with at most
  eight by-value `i64` or `bool` inputs and an `i64` or `bool` result.
  The checked module and call tree must fit the scalar audit profile.
  Each case appends an entry that calls the selected provider. A reflexive
  entry postcondition satisfies the audit's assertion requirement while
  leaving the provider's actual postconditions in force. A Boolean return
  becomes 1 for true and 0 for false.
- The driver recomputes guided domains and validates identity, revision,
  source digest, parameter order, types, exclusions and product size.
  Each candidate is a tuple of canonical scalar strings in parameter order.
  A reduced counterexample gets the first slot. Its execution must produce
  a postcondition failure. `--max-cases` ranges from 1 to 16 and defaults to
  8. Products within budget receive complete enumeration. Larger products
  sample corners, single-coordinate changes, the midpoint and early tuples
  within budget. The sample can differ from the compiler's internal stream.
- `--max-controls` ranges from 0 to 8 and defaults to 4. Controls substitute
  a hole, the predecessor of the minimum, or the successor of the maximum
  in one coordinate at a time, skipping duplicates and out-of-type values.
  They have a separate budget. A rejected candidate due to a residual guard
  still counts as a failure. Empty products run no probes.
- `mode` reports coverage of the planned product. Inspect each row's
  individual lane status for execution coverage. An absent host, malformed
  result, unsupported failure (including arithmetic), timeout or refused
  build cannot earn strict success. The bounded commands run serially.
  Every row performs a separate build for each available compiled target.

To review a proposed repair, use the [two-revision backend comparison](BACKEND-DELTA.md).
It exercises the old failing inputs even when the new domain excludes them.

## Exercise higher-order interactions

Use `--strength 2`, `3` or `4` to try combinations from the
[boundary planner](PAIRS.md). For each parameter it selects the outer two
ranks at either end of the admitted domain, skipping excluded values.
Small products retain exact enumeration. For larger products a guided
witness still comes first, then distinct boundary rows, then ordinary
candidates if there is space. The controls retain their independent budget.

The [three-argument provider](../../benchmarks/cross-language-v1/intent/triple-provider.spx)
violates its contract only at `(99, true, true)`. Using the same tools as
above, run from the repository root with fresh report paths.

```sh
set -- --compiler "$SPX" --clang "$CLANG" --node "$NODE" \
  --source "$PWD/benchmarks/cross-language-v1/intent/triple-provider.spx" \
  --scratch "$SCRATCH" --function triple.edge --max-cases 4 --max-controls 1
python3 -I -B "$tool" "$@" --brief
python3 -I -B "$tool" "$@" --strength 3 > "$REPORT"
python3 -I -B "$tool" "$@" --strength 3 --verify "$REPORT" --brief
```

The ordinary sample is incomplete. At strength three the interpreter,
native executable and Core Wasm agree on a failed postcondition. Both
results exit 1 in strict mode. Changing strength invalidates a replay
even when the two strengths would choose identical calls.

`semaprax.backend-interactions.v1` and its
`semaprax.backend-interactions-brief.v1` projection bind the planner digest,
requested strength and first agreed candidate failure. The separate
`witness` is the compiler's guided counterexample, if any. At each size
up to the smaller of arity and strength, `obligations` counts distinct
boundary assignments, `planned` counts those in candidate calls and
`covered` counts those with at least one identical return on all three
backends. A failed, missing or divergent observation earns no credit.
Controls never contribute. Even complete boundary coverage of a sample
cannot establish a successful exhaustive result.

## Interpret and replay a report

`semaprax.backend-matrix.v1` binds source, driver, direct tool digests,
function, budgets, checked provider snapshot, guided receipt and each
generated entry's source, graph, revision and observations. Each build's
artifact is checked across execution by the single-entry audit. The matrix
excludes build-specific artifact hashes from its semantic replay format.
`--brief` emits counts, mode, verdict, witness and the SHA-256 digest of
the full LF-terminated report. `--verify` requires the full report, reruns
the explicitly selected source and compares complete bytes before output.
Stored reports never choose tools or programs.

| Decision | Meaning |
| --- | --- |
| `agreed_return` | All candidates returned equal values, controls failed as expected, and guided checking passed on the complete product |
| `agreed_failure` | A candidate produced a contract failure on all three backends |
| `disagreement` | Backend outcomes differ or an expected control or witness outcome failed to reproduce |
| `incomplete` | Evidence is missing or the product cannot earn a complete positive verdict |
| `empty_domain` | No tuple to execute |

Disagreement exits 1. `--strict` exits 1 for every decision other than
`agreed_return`. Other reports exit 0. Invalid provider input, drift,
malformed requests and replay mismatch exit 2 without a verdict.

The tools and generated programs run with the operator's permissions.
Keep the filesystem stable and use only trusted inputs. The same
[host and provenance limitations](BACKENDS.md) apply. This local experiment
cannot establish frame identity, complete trace equivalence or general
machine-code correctness.

## Focused regression tests

```sh
SPX="$SPX" CLANG="$CLANG" NODE="$NODE" TMPDIR="$SCRATCH" \
  python3 -I -B -m unittest discover -s scripts/verification_audit -p test_matrix.py -v
```
