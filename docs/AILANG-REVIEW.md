# AILANG review | What can an agent trust after one command?

Status: Historical comparison.

Audience: language designers and benchmark maintainers.

[Source snapshot](https://github.com/sunholo-data/ailang/tree/9fad89efdb6eb53162d8a55c8551a0a13762613b) · [Tested release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0) · [Local reproduction](../benchmarks/cross-language-v1/ailang/README.md) · [Draft PR](https://github.com/wavect/semaprax/pull/1022)

## Measurement scope

**26 December 2026.** The 36 reviews in this series used releases from v1.1.0
through v1.3.0 for their AILANG runs. Each review retains its own source and
executable pins. By [v1.6.4](https://github.com/sunholo-data/ailang/blob/v1.6.4/changelogs/v0.32-current.md#L19-L29)
the default engine was a bytecode VM. The v1.6.3 entry already describes that
default and changes to map and set storage. The timings here cannot predict
how the newer engine performs. Issue states reflect the dates of the reviews.

We reviewed the development branch at `9fad89e` and ran the separately
released v1.1.0 arm64 executable at `154bc3a`. Source observations below
refer to the former. Runtime results refer to the latter. The most useful
distinction is between a function passing type checks, its contracts being
checked on particular inputs, and a model establishing a property over a
whole domain. One zero exit code cannot tell a caller which of these happened.

## How AILANG organizes the work

AILANG combines a functional core, type inference and explicit effect rows
with contracts, inline tests and an integrated language server. Its
[overview](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/README.md#key-features) explains the intended workflow.
The CLI, evaluator, bytecode, verification, example corpus and agent
coordinator each have different responsibilities. Three useful implementation
patterns emerge from the source.

1. The [check command](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/ai_check.go#L155-L227)
   accounts for obligations even when verification is disabled. A shared
   [outcome policy](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/verification/outcome.go#L41-L125)
   separates skipped, partial, unavailable and conclusive results. The
   [evidence format](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/verification/evidence.go#L13-L68)
   records numeric assumptions. This matters when an agent reads the word
   `verified` and decides whether to stop.
2. [Package events](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/messaging/pkg_events.go#L150-L224)
   distinguish additions, signature changes and contracts. An
   [upstream regression](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/messaging/pkg_events_contracts_test.go#L25-L45)
   checks that adding an export cannot obscure a new precondition elsewhere.
   A useful interface comparison must preserve simultaneous changes.
3. [Budget frames](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/effects/budget_frame.go#L3-L32)
   account for nested calls and check all affected limits before charging.
   [Trace collection](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/effects/context_trace.go#L9-L32)
   checks the collection level before constructing per-call data. This
   suggests two separate measurements for agents, bytes delivered and work
   done internally. An output cap alone says nothing about total checker cost.

The [benchmark curation guide](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/benchmarks/CURATION.md#L139-L155)
requires comparable inputs and attention to timeouts. Its
[confidence-based selection](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/eval_confidence.go)
also addresses which tasks are still informative. We used one shared,
deterministic algorithm and deliberately faulty controls. We did not run
a model-generation tournament. The open [agent mission PR](https://github.com/sunholo-data/ailang/pull/2828)
and [Windows timing triage PR](https://github.com/sunholo-data/ailang/pull/2849)
were process evidence only. None of their proposals were assumed shipped.

## Separate check acceptance from evidence coverage

[OPT #1240](https://github.com/wavect/semaprax/issues/1240) through #1242
added a [standalone audit](../scripts/verification_audit/README.md).
It checks the same private snapshot, reconciles the compiler's revision
with the graph and counts preconditions and postconditions separately.
The optional list of assertion roots is explicit. Unsupported roots and
cases that never ran remain visible. In strict mode an omitted or empty
case inventory, incomplete graph or any non-returning case prevents success.
A brief retains counts for omitted cases, the decision and the full report
digest. Replay regenerates the full report before accepting it.

The distinction has a concrete consequence. A well-typed zero-argument
assertion can compile, call a changed function, and fail its postcondition.
The live tests require that outcome to remain visible even if the brief has
no space for individual rows. Requires-only functions count as contracted.
The audit's finite cases do not request a solver proof. The separate
periodic analysis below has a different scope.

[OPT #1243](https://github.com/wavect/semaprax/issues/1243) through #1245
added a [checked interface diff](../scripts/graph_review/API_DIFF.md).
For explicit persistent IDs it compares names, ordered parameter types
and modes, return ownership, added and removed effects, and ordered
clause digests in each phase. A shortest call path in each revision
explains why a selected consumer may be affected even after an edge has
disappeared. The live test renames a function under a stable ID, changes
its precondition and removes the caller's dependency. A textual clause
change cannot establish logical weakening. Expression IDs can also change.
Use [general impact](../scripts/graph_review/IMPACT.md) for body edits.

## What happened on the Gregorian task

The [upstream task](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/benchmarks/contract_leap_year.yml#L10-L49)
specifies the exact leap predicate. For month length it only requires a
result from 28 through 31. Returning 29 for February 1900 would satisfy
that range. This is why the exercise includes an independent month oracle.

| Observation | AILANG v1.1.0 | SEMAPRAX |
| --- | --- | --- |
| Seven requested results | Evaluator matched all | Interpreter, native and Core Wasm each matched all |
| 4,800 months, 1600–1999 | All ten evaluator batches matched | All ten batches matched on each backend |
| Months 0 and 13 | Precondition failed | Precondition failed on all three |
| Faulty divisibility-by-four shortcut | Evaluator caught the failed postcondition | All three caught the failed postcondition |
| Additional VM control | Checked execution refused with CTR004. Unchecked execution returned 29 instead of 28. | The three tested lanes retained the checks. |
| Static analysis of the shortcut | Z3 found year 500 | The periodic model found year 100 and replayed the failure in the interpreter |

The VM refusal matches [AILANG #2616](https://github.com/sunholo-data/ailang/issues/2616).
It is distinct from evaluating the contract and finding it false.
The [execution record](../benchmarks/cross-language-v1/ailang/calendar/local.json)
contains 20 cases on four lanes, plus two separate VM probes and two
strict AILANG solver runs. Each 480-month batch adds 480 independent
zero-or-one matches. No wrong answer can be canceled by another match.
These runs measure behavior, with no speed ranking. OPT #1252–1254.

AILANG's strict solver verified both baseline obligations and found one
counterexample on the mutation. Its response explicitly states that runtime
equivalence was not established. SEMAPRAX's existing
[SMT fragment](SMT-DISCHARGE-V1.md) excludes this remainder expression.
The new [periodic checker](../scripts/graph_review/PERIODIC.md) uses the
actual checked graph. Every occurrence of an unrestricted year must be a
divisibility test or a direct argument to the selected predicate. Signed
and Euclidean remainder agree about zero. The least common multiple of
4, 100 and 400 is 400, so one representative per class suffices for the
admitted model, including negative years. This yields
[400 predicate and 4,800 consumer cases](../benchmarks/cross-language-v1/ailang/calendar/periodic.json).
The [counterexample receipt](../benchmarks/cross-language-v1/ailang/calendar/shortcut.json)
also binds the interpreter result. This narrow analysis leaves production
backend correctness and SMT certificates unchanged. OPT #1255–1256.

## Cost of a useful diagnostic

[AILANG #2618](https://github.com/sunholo-data/ailang/issues/2618) describes
a terse type error and [#934](https://github.com/sunholo-data/ailang/issues/934)
describes cascading errors. On the tested release a Boolean returned where
an integer was required produced a generic `ERROR` code with a location in
the message. The separate malformed-parameter control produced a specific
`PAR_PARAM_NAME` and a source excerpt. The difference matters when an
adapter would otherwise treat all diagnostics as equally structured.

[OPT #1249](https://github.com/wavect/semaprax/issues/1249) through #1251
added [bounded diagnostic pages](CANONICAL-COMMENTS-V1.md#bounded-diagnostic-pages).
The agent can now read the exact code, compiler help, source excerpt, raw
byte ranges and UTF-16 coordinates for the first problem while retaining
the overall result and error count. The following are complete response
costs in o200k tokens on [matched SEMAPRAX snapshots](../benchmarks/cross-language-v1/ailang/diagnostics/local.json).

| Errors | Compact `check` | First `explain` page, 700-byte cap | All enriched pages |
| ---: | ---: | ---: | ---: |
| 1 | 110 | 201 | 201 |
| 16 | 646 | 213 | 3,405 |
| 128 | 4,896 | 221 | 28,621 |

For 128 errors the first page saved 95.5% of the compact report's tokens.
It held one diagnostic. Fetching every page cost 5.85 times as many tokens
and rechecked the source each time. Use `check` for complete inventories.
AILANG's single type-error reply used 175 tokens and included verification
metadata. These protocols carry different information. The percentage is a
within-SEMAPRAX comparison. It excludes requests and model reasoning.

## Discoverability changed the shipped guide

The [AILANG example search](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/examples.go#L135-L190)
returns ranked matches and supports a separate show operation. Its
[corpus resolver](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/examples_corpus.go#L38-L78)
also made working directory selection important. Running from the
SEMAPRAX repository found an unrelated `examples/` without a manifest.
The controlled runs used empty scratch directories for the embedded corpus.

[OPT #1246](https://github.com/wavect/semaprax/issues/1246) through #1248
added a [guide search helper](../scripts/guide_examples/README.md).
It rechecks whole examples from the selected compiler, validates intentional
errors separately and paginates without cutting a module in half.
A shared `recursion` query [initially found zero SEMAPRAX examples](../benchmarks/cross-language-v1/ailang/discovery/before.json).
[OPT #1257](https://github.com/wavect/semaprax/issues/1257) added a
[bounded triangular-number example](AGENT-QUICK-REFERENCE.md#bounded-recursion).
It formats canonically and returns 55. The [final run](../benchmarks/cross-language-v1/ailang/discovery/local.json)
found one complete example for that query.

| Same literal query | AILANG hits returned, limit 3 | SEMAPRAX guide matches |
| --- | ---: | ---: |
| `control flow` | 3 | 2 |
| `recursion` | 3 | 1 |
| `flow.digit_sum` | 0 | 1 |

A search hit and a checked source module have different value and cost.
The known stable ID also favors SEMAPRAX. The reports preserve each
request, response size and internal compiler costs separately. AILANG
retains a broader shipped discovery surface, general SMT support and
agent orchestration. This review does not establish parity for effect
budgets, editor protocols, package publishing, model task success or
hosted execution. All evidence is local and the full gate was excluded.
