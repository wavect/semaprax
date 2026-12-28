# AILANG review II | What changes for an existing caller?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

The [first review](AILANG-REVIEW.md) measured verification coverage,
Gregorian contracts, discovery and diagnostic pages. This pass tests
changes that can still surprise an agent after an individual check passes.
We reviewed AILANG [development source](https://github.com/sunholo-data/ailang/tree/9fad89efdb6eb53162d8a55c8551a0a13762613b)
and ran the separate [v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0).
The release identifies commit `154bc3aa5df701f331cfe7da7e44038e5060b26a`.
[Local setup and tool identities](../benchmarks/cross-language-v1/ailang/README.md)
describe the distinction. These are local observations from one machine.

## A changed contract can pass verification

AILANG's [package change classifier](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/messaging/pkg_events.go#L149-L202)
has an important guard against false reassurance. If only one signature
inventory records contracts, it returns unknown. When both record them,
a changed contract line on an existing export gets the contract-change
classification. A change to a newly added function has different implications.
This is useful for routing review, but a changed line alone does not tell
an existing caller which input it lost.

SEMAPRAX already had [structural interface diffs](../scripts/graph_review/API_DIFF.md).
The new [positional comparison](../scripts/graph_review/CONTRACT_ORDER.md)
decides implication on a restricted order fragment. It checks every input
class, including intervals adjacent to signed endpoints. It finds *local*
contradictions. For example, a requirement `x < y` and guarantee
`x < result && result < y` leave no integer result when `y` is the
successor of `x`. An empty set of permitted results cannot by itself
establish an improvement.

In the [rate experiment](../benchmarks/cross-language-v1/ailang/contracts/README.md),
both implementations satisfy their own declarations for the driver using
input 1. The new one admits a return of 0, which previously violated the
contract. It also rejects the old input 0. SEMAPRAX found both witnesses
using only the two declarations. Separate execution confirmed both.
AILANG's [strict caller checks](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/ai_check.go#L119-L130)
also found the precondition violation when we provided the caller using 0.
The two tests answer different questions. Retain the verifier for the
implementation, compare the contract for consumers that may be absent from
the checkout, and exercise concrete callers for observed behavior.

The unchanged and reverse-direction controls pass. General arithmetic,
higher-order contracts, package-wide substitutability and verified machine
code remain outside this decision procedure. The analyzer uses fresh checked
graphs, and the partition argument has finite reference tests. It has no
machine-checked soundness theorem.

## A surviving change can supply a missing test

AILANG [replays bounded verifier models](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/verify_witness_replay_e2e_test.go#L9-L32)
before treating them as counterexamples. Its [shrinker tests](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/testing/shrink_test.go#L20-L80)
exercise smaller values. SEMAPRAX already has [property witnesses](PROPERTY-WITNESS-V1.md).
The new use case starts with a change that existing assertions missed.

The [matched experiment](../benchmarks/cross-language-v1/ailang/mutation/README.md)
changes a nonzero branch from 20 to 21. Both languages passed the weak
`choose(0) == 10` assertion. Both detected the change with
`choose(1) == 20`. Reversing the operands of the equality in the
implementation preserved the sampled outcomes. These results establish
the value of the added case. They cannot establish a mutation score.

The [paired witness tool](../scripts/graph_review/paired/README.md)
requires a live survivor and stable checked interfaces. It found a difference
at 3 and reduced it to 1. The proposed assertion passed against the original
source and failed against the candidate. A rejected precondition, exhausted
budget or unrelated runtime failure cannot stand in for two different
successful returns. Review the observed baseline before adopting the
proposed test. A buggy baseline would otherwise become a new requirement.

## Costs depend on the question

The reports about [terse diagnostics](https://github.com/sunholo-data/ailang/issues/2618)
and [missing clause context](https://github.com/sunholo-data/ailang/issues/2558)
suggest separating an overview from location-specific advice. The new
[triage projection](CANONICAL-COMMENTS-V1.md#grouped-diagnostics)
counts every error and warning, with a representative and an ordinal for
`explain`. An omitted group still contributes to the outcome. A group
does not establish that one edit will fix every occurrence.

| Independent mismatches | AILANG errors reported | AILANG tokens | SEMAPRAX check | Triage | Triage + first detail |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 175 | 110 | 142 | 343 |
| 16 | 1 | 175 | 646 | 138 | 351 |
| 128 | 1 | 175 | 4,896 | 146 | 367 |

The [matched trial](../benchmarks/cross-language-v1/ailang/diagnostics/README.md#repeated-return-mismatches)
counts complete `o200k_base` responses. SEMAPRAX reported every injected
mismatch in each file. For a single failure use `check`. For 128 repeated
failures, triage plus one detail used **92.5% fewer response tokens**
than all compact SEMAPRAX rows. It also carried fewer individual locations.
AILANG's 175-token response reported only the first failure. These costs
exclude input retransmission, tool wrappers, latency and the number of
repair turns. Neither the [agent mission](https://github.com/sunholo-data/ailang/pull/2828)
nor [Windows timing triage](https://github.com/sunholo-data/ailang/pull/2849)
provides a controlled measurement for this comparison.

## Inspect capability boundaries separately

AILANG's [registry test](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/builtins/stdlib_delegation_test.go#L45-L56)
documents why scanning registration source missed constant-based names.
Its [effect checks](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/pipeline/effect_soundness_test.go#L42-L108)
exercise independent grants. These patterns led to a [live SEMAPRAX audit](../scripts/surface_audit/README.md)
of exact-ID help, catalog facts and freshly checked documentation. Five of
879 declarations were selected. All five matched. A near-prefix and an
unknown ID failed. Eight source checks distinguished missing module permission
(`SPX-E101`) from missing function effects (`SPX-E102`), including cases
with an unrelated valid grant.

A source calling `file_read_text` passed with `fs.read`, but the v1
manifest refused it. A declaration using `filesystem.read` did project.
The spellings cannot be substituted to obtain a grant. The audit makes
the coverage gap reproducible and leaves the manifest vocabulary unchanged.
No fixture read host files through the program being checked.

## Limits and minimums are independent

AILANG's [effect documentation](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/docs/docs/reference/effects.md#L286-L327)
describes dynamic checks at operation entry and normal return. The
[frame implementation](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/effects/budget_frame.go#L95-L144)
increments the frame counter for an effect with a maximum, then checks
minimums against those counters. This is consistent with the separate
release observations. A minimum-only function printed a line and reported
`min=1, actual=0`. Adding `@limit=1` allowed the same print to pass.
Calling the minimum-only helper from `main` reproduced the discrepancy.
The upper limit of one did stop the second print.

The [SEMAPRAX review](../scripts/graph_effects/README.md) counts modeled
host-operation entries. Shortest call paths explain reachability. Repeated
call expressions contribute separately even when a graph edge is deduplicated.
The upper bound includes possible paths. The lower bound only applies to
normal returns. Branches use per-effect extrema. Unknown constructs and
misspelled limits cannot pass as zero. Minimum-only and combined policies
are checked separately and retained in compact evidence.

[Paired budget observations](../benchmarks/cross-language-v1/ailang/budgets/README.md)
separate the AILANG runtime from SEMAPRAX static checks. AILANG supports
dynamic budget enforcement and repeated prints. The selected SEMAPRAX
transcript profile rejects two `stdout_write` sites during compilation.
The reviewer supplies no runtime enforcement, authority, minimum on error
paths, physical I/O bound or evidence of actual execution.

## Verification scope

Each linked directory gives focused commands and the checked inputs.
Use a private scratch directory and trusted tool paths. The local run
used one check at a time, with the external language confined to scratch
writes and network access disabled. Compiler changes were checked with
the filtered `projections editor_buffer` integration tests and the
`offline_package` CLI usage snapshot. No full gate, widened changed
route, CI certification or release qualification was attempted.

The [OPT issues](https://github.com/wavect/semaprax/issues?q=is%3Aissue%20label%3AOPT)
for this pass run from [#1258](https://github.com/wavect/semaprax/issues/1258)
through [#1275](https://github.com/wavect/semaprax/issues/1275).
