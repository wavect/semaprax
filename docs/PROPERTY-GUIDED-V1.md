# Guided property search v1

Status: Command reference.

Audience: SEMAPRAX developers and agent tooling authors.

Use `--guided` when a narrow precondition filters out the usual scalar lattice.
This opt-in command checks one explicit function ID. The ordinary
[property report](PROPERTY-TESTS-V1.md) and [property witness
example](PROPERTY-WITNESS-V1.md) retain their existing formats and streams.
It takes `i64`, `i32`, `u8`, `usize` and `bool` parameters or one
[optional or flat record input](PROPERTY-TESTS-V1.md#optional-inputs). The ordinary
report also generates text and lists. To inspect a passing implementation for underconstrained results, use
[alternate result checks](PROPERTY-MUTATIONS-V1.md). To compare concrete
executions, run the [backend matrix](../scripts/verification_audit/MATRIX.md).

```text
semaprax properties <file> --guided <stable-id> [--max-cases N] [--seed N] [--max-probes N] [--case-timeout-ms N] [--strict] [--verify <receipt>] [--brief|--expand <sha256>]
```

A search that exceeds its [wall-time limit](TEST-CASE-TIMEOUT-V1.md) has the
outcome `timed_out` and exits 4, also without `--strict`.

For example, save this as `demo.spx`.

```spx
module demo;

@id("demo.gap")
fn gap(x: i64) -> i64
    requires 10000 <= x && x < 10003
    ensures result != 10001
{ x }

@id("app.main")
fn main() -> i64 { 0 }
```

```sh
semaprax properties demo.spx --guided demo.gap --max-cases 4 > gap.json
semaprax properties demo.spx --guided demo.gap --max-cases 4 --verify gap.json --strict
```

The first command finds a counterexample at the second candidate, `x = 10001`.
The second command regenerates the receipt, compares the complete bytes and
returns 3 for the confirmed violation. Only the shell redirection writes a file.

## Candidate domains

The compiler checks the module, selects an explicit ID and applies the
admission of the ordinary report: a body with a `match`, a `?` or a variant
construction and a `Result` or `Option` result are evaluated by the reference
interpreter. Guided scalar inputs are restricted to at most 64 by-value `i64`, `i32`,
`u8`, `usize` and `bool` parameters. `--mutate-results` keeps the scalar
analyzer and `i64` and `bool`. A
zero-argument function has one candidate. Unsupported analysis is deferred.

For a single `Option<bool>`, or one admitted flat record of one to eight
fields containing only `bool` and `Option<bool>`, guided search uses the
exact finite product. A bool ranges from `false` to `true`. An optional bool
ranges from `None` through `Some(false)` to `Some(true)`. The rightmost field
varies fastest. The reported domain minimum and maximum are whole parameter
values, and `total` is the exact product size.

When the product fits `--max-cases`, guided search visits its values in
order until completion, the first counterexample or a deferral.
Otherwise it remains an incomplete sample of unique ranks
`floor(i * (total - 1) / (budget - 1))` for `i` from zero to `budget - 1`.
A one-case budget selects rank zero. Other admitted optional and record inputs
use the ordinary sample sequence, with `mode: "sample"`, empty `domains`,
`total: null` and `complete: false`. Strict mode returns 3 on a
counterexample and 4 for passing incomplete samples. Exhaustion establishes
coverage only for this finite input domain under the reference interpreter.
Mutation audit remains restricted to its original scalar inputs.

The [permissions example](../benchmarks/cross-language-v1/ailang/permissions.md)
has two optional booleans and one required boolean. A budget of 18 covers
every combination. With 17 the control stays inconclusive.

For scalar inputs, use the following search.

* Start with every value of the parameter's type. Intersect all
  `requires` clauses and their top-level `&&` terms. Recognize direct parameter
  comparisons against literals in either order, including negative integers,
  strict bounds, equalities and exclusions, and boolean `flag` or `!flag`.
  Intersect repeated bounds, deduplicate exclusions and discard holes outside
  the resulting interval. Endpoint arithmetic uses wider integers.
* Retain unsupported predicates, such as disjunctions, arithmetic or comparisons
  between parameters, for evaluation. `residual_guards` counts these terms.
  Every proposed tuple still runs through the original ordered preconditions,
  body and postconditions with lazy booleans. An inferred empty domain runs no
  candidates. Errors outside the candidate set can remain unobserved.
* For a nonempty product within `--max-cases`, visit ascending admissible values
  with the rightmost parameter varying fastest and `false` before `true`.
  Otherwise sample distinct tuples, starting with the low and high corners,
  then one-coordinate corner changes, surviving neighbors of holes, zero,
  ±1 and adjacent bounds as space permits. Remaining rows use the ordinary
  per-parameter seeded streams modulo each domain's size. Duplicate draws
  fall back to the next unseen product row. This gives no statistical guarantee.
* A failed postcondition stops candidate search. Greedy reduction replays
  preconditions and keeps only candidates that still violate the same first
  postcondition. A reduced example need not be globally minimal. Probe outcomes
  are separate from candidate counts. A violated callee postcondition counts
  as a runtime failure, with the callee and clause recorded separately.

## Receipt and decisions

The CLI emits a single compact JSON line with final LF, at most 65,536 bytes.
The `semaprax.property-guided.v1` receipt binds the checked graph `revision`,
the [property source digest](PROPERTY-TESTS-V1.md) `source_sha256` over exact
input bytes, `stable_id`, decimal string `seed`, `max_cases` and `max_probes`.
Its `authority` is `none`. The source is revalidated before output. Replay
accepts a bounded regular receipt file and compares bytes including LF. The
caller supplies the file, ID and options again. The receipt never selects code
or grants permissions.

* `domains` lists each `parameter`, `type`, admissible `min` and `max`, `excluded`
  values and exact `size` as strings. Empty extrema are null. `total` is the
  decimal product before residual guards, or null on unsigned 128-bit overflow
  or admission deferral. `mode` is `empty`, `product`, `sample` or `deferred`.
* `attempted` counts dispatched candidates. `passed`, `filtered` and `runtime`
  count completed outcomes of those kinds. A stopped failure or deferred case
  also contributes to `attempted`. `complete` means every tuple in a nonempty
  product received an outcome. It can coexist with a runtime failure or a
  final-tuple counterexample. `ensures` counts declared postconditions. `steps`
  includes the analyzer's scanning, evaluation and reduction work.
* `observation.outcome` is `empty_domain`, `deferred` (with a reason),
  `no_counterexample_observed` or `counterexample` (with zero-based case and
  postcondition indices, original and reduced tuples, probes, accepted changes
  and stop reason). `first_runtime` is null or carries a reason, case index
  and arguments. `observation.first_callee_failure` records the first nested
  postcondition violation if observed.

Limits are 1–4096 cases (default 64), 0–4096 probes (default 4096), unsigned
64-bit seed (default `0x9e3779b97f4a7c15`), one million analyzer steps and
call depth 16. Numeric flags require canonical unsigned decimal input.
Duplicate flags are rejected.

| Exit | Decision |
| --- | --- |
| 0 | Report emitted. With `--strict`, every candidate received an outcome, at least one passed, and the function had postconditions with no observed counterexample or runtime failure. |
| 1 | Supplied receipt differs from fresh output. No receipt is printed. |
| 2 | Invalid input, analysis error, source drift or size limit. |
| 3 | `--strict` found a counterexample. |
| 4 | `--strict` found the result inconclusive, including sampling, empty or fully filtered domains, absent postconditions, runtime failures and deferrals. |

Strict status does not change receipt bytes. A successful finite search concerns
only this checked analyzer, source and candidate domain. It provides no static
proof or target execution evidence.

Focused regressions live under `guided_` in `tests/property_tests_v1.rs`.

## Request a smaller response

Append `--brief` to receive one `semaprax.property-brief.v1` line. The
`id`, `attempted`, `passed`, `filtered` and `runtime` fields identify
the target and summarize the work. `evidence` is the SHA-256 digest of
the complete guided JSON including its terminal LF, with the `sha256:`
prefix. A `counterexample` includes the zero-based `clause` and reduced
`witness`. A `complete` outcome means the strict decision succeeded for
the bounded input set. Other outcomes identify why it could not succeed.

| Outcome | Meaning |
| --- | --- |
| `empty_domain` | Intersected constraints admitted no inputs |
| `deferred` | Unsupported analysis or exhausted work, with a reason |
| `runtime_failure` | An attempted execution failed, with its first reason |
| `no_postconditions` | No postcondition was available to check |
| `sampled` | Only part of the inferred domain was visited |
| `all_filtered` | Residual guards rejected the entire enumerated set |

Pass `--expand <sha256>` instead of `--brief` on a fresh invocation
with the same source, target and options. The compiler recomputes the
full report and prints it only on an exact digest match. A mismatch
exits 1 with empty stdout. Malformed selectors or conflicting modes
exit 2. `--verify` always compares a complete receipt, including when
the requested output is brief. Both views keep the same strict decision.
Fetching both incurs two computations and both response costs. For
auditing every case, request the complete receipt once.
