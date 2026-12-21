# Which generated tests find the defect?

Status: Comparative review.

Audience: language designers, compiler developers and agents choosing test strategies.

21 December 2026 · [Prior study](INTENT-TESTS-REVIEW.md) · [Reproduction](../benchmarks/cross-language-v1/intent/INTERACTIONS.md) · [Responses and generated files](../benchmarks/cross-language-v1/intent/interactions.json)

A passing generated test can hide a defect at a valid input. We put
the same fault at two points in a square. Intent's generated test
found the fault at (50, 50) and missed (100, 100). A search of only the
boundary values would have the reverse blind spot. SEMAPRAX now lets
the caller include the median, shows which combinations actually ran
and preserves any counterexample from its separate guided search.

This fourth study uses [Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md). Its upstream
HEAD was unchanged when checked. The [open issue](https://github.com/lhaig/intent/issues/1)
concerned a directory listing, and there were no open pull requests.
The experiments follow the implementation and accepted design decisions.
The [agent interface](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0049-agent-interface.md)
remains a research proposal at this revision.

## Run the generated test as delivered

We ran `intentc test-gen --emit` on a public function, then
`intentc test --target js` on the sibling file. This exercises the
[CLI's import construction](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/cmd/intentc/main.go#L449-L477),
the [generator](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/testgen/intentgen.go#L97-L189),
type checking, JavaScript emission and execution where admitted.
The companion driver keeps generated text and test results separate.

The [multi-parameter design](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0037-testgen-multi-param-iteration.md)
trades exhaustive inputs for deterministic, reviewable loops.
The code emitted two nested loops despite a generated header still
describing multi-parameter iteration as future work. For two integer
parameters the [per-axis cap](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/testgen/intentgen.go#L211-L231)
is 31. In our [square](../benchmarks/cross-language-v1/intent/wide.intent),
each parameter ranges from 0 to 100. The generated loops take 35 through
65 inclusive. A successful pass visits 961 of 10,201 possible tuples
(9.42%). The CLI reports one passing test block. A failure can stop the
block before it finishes those iterations.

| Defect or control | Intent-generated JavaScript test | SEMAPRAX pair audit |
| --- | --- | --- |
| Wrong answer at (100, 100) | Passed | Failed at (100, 100) |
| Same defect moved to (50, 50) | Failed | Failed with `--midpoints --max-cases 25` |
| Repaired square | Passed | 24 of 24 boundary obligations covered |
| Mixed `Int` and `Bool` with an input reference in the postcondition | Generated file rejected before execution | Failed at (100, true) |
| Same mixed interface, repaired implementation | Generated file still rejected | 14 of 14 obligations covered |
| Mixed interface with a constant postcondition | Passed on faulty and repaired programs | Failed on the fault and passed after repair |

The [mixed source](../benchmarks/cross-language-v1/intent/mixed.intent)
requires the result to equal `x`. The generator's
[default arguments](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/testgen/intentgen.go#L314-L339)
produce `edge(1, true)`, then an assertion compares that return with
`x`. No local variable binds the parameter in this generated scope.
Both the original and the repaired file failed at line 19, column 19.
Replacing the promise with a constant and changing the body to match
except at (100, true) isolates the sampling issue. The generated call
now succeeds, yet misses the fault. The SEMAPRAX
[interpreter route](INTERPRETER-V1.md#locate-a-failed-contract)
checks the original contract with actual arguments in the callee.

These are two useful lessons for a generator. Check generated source
as a consumer would. Also distinguish a test that failed to compile,
a single example that passed and an enumerated domain. Sixteen focused
upstream Go tests passed, including syntax and fallback cases. The
consumer-level mixed-type failure was observable in the live comparison.

## What coverage measures

The [new pair audit](../scripts/verification_audit/PAIRS.md) exercises
the checked scalar function itself. For the square, each axis has
boundary values 0, 1, 99 and 100. Eight individual values plus sixteen
pairs give 24 obligations. For the mixed interface there are six single
values and eight pairs. The planner stores obligations without allocating
the full source domain. A returned call earns credit. A failed
postcondition records a witness and a precondition rejection records
a gap.

| Input | Planned calls | Returned | Credited obligations | Strict outcome |
| --- | ---: | ---: | ---: | --- |
| Faulty mixed function | 8 | 7 | 13 / 14 | Counterexample |
| Faulty square | 16 | 15 | 23 / 24 | Counterexample |
| Midpoint fault with medians | 25 | 24 | 34 / 35 | Counterexample |
| Repaired square with four calls | 4 | 4 | 12 / 24 | Incomplete |
| Repaired square with `x <= y` | 16 | 10 | 18 / 24 | Incomplete |
| Repaired square | 16 | 16 | 24 / 24 | Covered |

A first local implementation always chose 100 on the first axis for
a four-call budget. The sequence (100, 100), (100, 99), (100, 1),
(100, 0) covered five singles and four pairs. Prioritizing unseen
values and opposite corners covers all eight singles and four pairs
in four calls. The six inadmissible pairs in the guarded square still
appear as missing. Increasing the budget cannot make those particular
inputs satisfy the precondition.

The [guided search](PROPERTY-GUIDED-V1.md) is a second source of
evidence. It found the upper-corner defect on its second candidate.
Its 25 candidates did not expose the midpoint fault. A concrete
median call found it. Conversely, a budget of one in the regression
suite lets a passing upper corner coexist with a guided counterexample
at the lower corner. Strict mode preserves that failure. Guided search
and interpreter calls each have their own budget. A covered boundary
set says nothing about untested interior values or arbitrary higher-order
interactions.

## A short verdict that retains scope

`semaprax test --summary` counts the test module's entry, named roots
and skipped helpers. `--case <id> --summary` counts the selected roots
only. A stale selection or over-budget report produces a refusal, with
no partial counts. The [command reference](PROJECT-TEST-SELECTION-V1.md#summary-counts)
shows which modes can be combined.

The [seven named cases](../benchmarks/cross-language-v1/intent/suite.spx)
include one broken nested call. The project has a passing entry in
addition to those seven cases. Its full summary reads
`suite 7 passed 1 failed 0 skipped`. In a separate control we fixed
the nested call and made the entry return 19. The summary stayed the
same and the command still exited 1. Counts alone cannot identify
the failing root. Use `--lines` for the identities of selected cases
or JSON to inspect the complete outcomes.

| Response | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Intent JavaScript quiet, seven cases | 42 | 16 | 16 |
| SEMAPRAX project summary, seven cases plus entry | 34 | 11 | 11 |
| Intent JavaScript quiet, one passing or failing filter | 42 | 16 | 16 |
| SEMAPRAX selected summary, one pass or failure | 27 | 8 | 8 |
| Intent all targets with per-case detail | 1,143 | 311 | 318 |
| SEMAPRAX portable summary | 75 | 34 | 34 |
| SEMAPRAX portable full report | 7,526 | 3,266 | 3,190 |
| SEMAPRAX square failure, compact JSON | 470 | 154 | 151 |
| SEMAPRAX square failure, full JSON | 11,010 | 4,122 | 4,044 |

These counts include each final newline. The summary saves 31.25%
compared with Intent quiet for this whole run and 50% on selected
counts. For a known case, the [previous study's](INTENT-TESTS-REVIEW.md)
four-to-six-token status lines can be shorter still. The cross-target
detail and aggregate rows contain different information. An agent
opening both the compact and full square failure spends 4,276 / 4,195
tokens. Ask for the full receipt directly when the next operation
needs the individual evidence. These figures do not measure runtime,
code generation cost, total conversation tokens or compiler throughput.

## Account for each target

Intent has a convenient [built-in multi-target command](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/compiler/test_runner.go#L171-L242).
The [aggregation logic](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/compiler/test_runner.go#L615-L733)
reports six passing names and one failure while all seven Wasm rows
are skipped. The repaired run passed seven names with the same skips.
A skip gives no evidence about the result a backend would produce.

The [portable command](../scripts/verification_audit/PORTABLE.md)
requires one trusted standalone SEMAPRAX module. We removed only the
test entry from the same project fixture. The command discovers the
named roots on a checked graph, generates a fresh checked entry per
root and executes that entry on all three targets. It supports exact
selection and keeps the individual wrapper, graph and artifact digests
in the full report.

| Execution path | Broken program | Repaired program |
| --- | --- | --- |
| Intent JavaScript | 6 passed, 1 failed | 7 passed |
| Intent Rust | 6 passed, 1 failed | 7 passed |
| Intent Wasm | 7 skipped | 7 skipped |
| SEMAPRAX interpreter | 6 passed, 1 failed | 7 passed |
| SEMAPRAX native executable | 6 passed, 1 failed | 7 passed |
| SEMAPRAX Core Wasm | 6 passed, 1 failed | 7 passed |

All three SEMAPRAX observations for `probe.nested` reported an
`ensures` failure before repair. The counts preserve the distinction
between agreement on failure and success. Running exactly `probe.good`
excluded its similarly named neighbor. A missing Node executable
produced an incomplete Wasm observation and nonzero exit in the live
regression. A byte replay repeated the selected cases independently.

This is a local audit script for at most 16 eligible roots, separate
from the built-in project interpreter command. It does not import an
arbitrary manifest, compile a multi-module project or compare every
runtime status payload. Native execution and Core Wasm observations
establish behavior for these calls only. They provide no general
machine-code correctness proof.

## OPT issues

- [#2091](https://github.com/wavect/semaprax/issues/2091) Give project test suites a one-line aggregate verdict
- [#2092](https://github.com/wavect/semaprax/issues/2092) Discover portable named tests from a checked standalone module
- [#2093](https://github.com/wavect/semaprax/issues/2093) Distinguish selected counts from whole project counts
- [#2094](https://github.com/wavect/semaprax/issues/2094) Contrast generated Intent tests with observed boundary executions
- [#2095](https://github.com/wavect/semaprax/issues/2095) Run the same named cases across interpreter, native and Core Wasm
- [#2096](https://github.com/wavect/semaprax/issues/2096) Keep short summaries fail-closed under invalid requests
- [#2097](https://github.com/wavect/semaprax/issues/2097) Plan boundary pairs for mixed scalar contract inputs
- [#2098](https://github.com/wavect/semaprax/issues/2098) Compare per-target evidence on matching named suites
- [#2099](https://github.com/wavect/semaprax/issues/2099) Separate agreement on failure from passing portable tests
- [#2100](https://github.com/wavect/semaprax/issues/2100) Test summary semantics against full execution envelopes
- [#2101](https://github.com/wavect/semaprax/issues/2101) Quantify coverage tradeoffs under small rerun budgets
- [#2102](https://github.com/wavect/semaprax/issues/2102) Prioritize pair interactions without masking missing coverage
- [#2103](https://github.com/wavect/semaprax/issues/2103) Replay a bounded multi-target suite without trusting old selections
- [#2104](https://github.com/wavect/semaprax/issues/2104) Report summary results within Intent’s quiet token budget
- [#2105](https://github.com/wavect/semaprax/issues/2105) Make the fourth Intent comparison reproducible and regression tested
- [#2106](https://github.com/wavect/semaprax/issues/2106) Execute every selected boundary tuple with concrete diagnostics
- [#2107](https://github.com/wavect/semaprax/issues/2107) Enforce strict observed boundary coverage and exact receipt replay
- [#2108](https://github.com/wavect/semaprax/issues/2108) Exercise cross-target case isolation under adverse inputs
- [#2109](https://github.com/wavect/semaprax/issues/2109) Test boundary coverage with mixed types and residual conditions
- [#2110](https://github.com/wavect/semaprax/issues/2110) Add a median input to complement scalar boundary pairs
- [#2111](https://github.com/wavect/semaprax/issues/2111) Guard against a green boundary check hiding a guided counterexample
- [#2112](https://github.com/wavect/semaprax/issues/2112) Reproduce generated mixed-type assertions and isolate their failure
- [#2113](https://github.com/wavect/semaprax/issues/2113) Keep three-target verdicts short and explicit about missing results
- [#2114](https://github.com/wavect/semaprax/issues/2114) Maximize distinct extremes under small coverage budgets
