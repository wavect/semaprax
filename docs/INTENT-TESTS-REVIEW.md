# Which tests actually ran?

Status: Comparative review.

Audience: compiler, testing and agent tooling contributors.

21 December 2026 · [Prior study](INTENT-TARGETS-REVIEW.md) · [Reproduce](../benchmarks/cross-language-v1/intent/RERUNS.md) · [Responses](../benchmarks/cross-language-v1/intent/reruns.json)

An agent fixing a failing contract needs three different answers. Which
tests are available at this revision? Which of them ran? Which clause
failed with which arguments? The [Intent test design](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0029-in-language-testing.md)
combines named tests, assertions and cross-target reporting. We kept the
short listing, added exact root selection, and made failure evidence and
test coverage available on demand.

## What a filter guarantees

We compiled [Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md) and ran its CLI against
[seven cases](../benchmarks/cross-language-v1/intent/suite.intent).
The [matched project](../benchmarks/cross-language-v1/intent/suite.spx)
uses the same names, arithmetic and broken postcondition. The
[driver](../benchmarks/cross-language-v1/intent/reruns.py) supplies the
manifest and the entry module. Intent ran generated JavaScript with Node
and generated Rust with Cargo. SEMAPRAX used the project interpreter.
These measurements concern the test commands and the returned evidence.
The [backend study](INTENT-TARGETS-REVIEW.md) covers separate execution paths.

| Request | Intent observation | SEMAPRAX observation |
| --- | --- | --- |
| Discover | Seven names in declaration order | Seven persistent IDs in stable order |
| Select `probe.good` | Also reports `probe.good_again` | Only `probe.good` runs |
| Select absent ID | Filtered list empty, execution exits 1 | Selection refused before execution with `SPX-F117` |
| Select `probe.four` | One pass reported, excluded body observable in the control | One pass with its own fuel record even when the suite entry returns 19 |
| Select `probe.nested` | JavaScript names the failed postcondition | Selected result names the callee, phase, clause and argument |
| Repair the callee | Seven names pass across the active targets | Seven pass, old revision and failure receipt refused |

The distinction is visible in the [runner](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/compiler/test_runner.go#L131-L242).
It finds substring matches before compilation and filters results again
after execution. The target annotation pass removes cases by target.
To test whether a name filter also isolated execution, we added a print
inside `probe.nested` and requested only `probe.four`. The
[Node driver](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/compiler/test_runner.go#L506-L587) tried
to parse the marker followed by seven results as JSON. It exited 1.
The archived `js_control` stderr contains both the marker and all seven
names. That establishes execution in the JavaScript control. It does
not establish which bodies run on every other target.

The SEMAPRAX [selector](../src/project/execution/selection.rs) checks
all IDs against the authenticated project first, then gives the interpreter
only the requested roots. Reversing two selectors produced identical
bytes. Normal calls from those roots still run. The ordinary suite keeps
its `main` check. [Command details](PROJECT-TEST-SELECTION-V1.md)
include exit status, limits and reasons for excluding helpers.

## What a green exit can hide

Intent's [target-specific annotation](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0031-target-specific-annotation.md)
lets a test declare a narrower target set. Restricting the broken test to
Rust and asking JavaScript for only that test returned `No tests ran.`
with exit 0. Requesting Wasm alone yielded seven skips and exit 0.
The multi-target report exposed seven Wasm skips, yet its summary counted
six passes, one failure and zero skips. The [aggregation code](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/compiler/test_runner.go#L615-L733)
counts names. A passing or failing target can therefore determine the
name's verdict even when another target skipped it.

Retain the per-target rows for a portability decision. Intent's
`--all-targets` and assertion syntax remain useful features. SEMAPRAX
rejects a native target on this selector and never gives an empty
inventory a pass verdict. Even a successful selection of all seven IDs
reports `suite_executed: false`. The selection says nothing about native
or Wasm execution.

## Locate the failing call

The caller receives `n = 40` and passes `41` into `probe.step`.
The incorrect implementation returns its input. The first postcondition
passes. The second requires `result == x + 1`. Intent's JavaScript output
includes that expression and its Rust row reports a failed test.
Intent also has [positions in verifier results](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0034-per-contract-source-positions.md).
For the concrete failing call we need the evaluated frame.

```sh
semaprax interpret benchmarks/cross-language-v1/intent/suite.spx \
  --function probe.apply --arg 40 --failure-site
```

The [interpreter report](INTERPRETER-V1.md#locate-a-failed-contract)
records the caller and its input, the inner `x = 41` and clause index 1.
The authored bytes occupy [180, 195) after a multibyte comment. The
zero-based UTF-16 range spans characters 12 through 27 on line 7, with
the end excluded. Replay reproduced the failure byte for byte including
exit 1. Returning `x + 1` produced 42. The previous receipt then failed
replay and a selection pinned to the previous revision failed separately.
This is evidence for one invocation. Intent's
[trust manifest](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0048-verification-trust-manifest.md)
is a research proposal. Neither a digest nor a passing replay proves
universal correctness of generated code.

## What each answer costs

Cells give response bytes followed by `o200k_base` and `cl100k_base`
tokens, including the trailing LF. Each response was encoded separately.
The compact JSON binds the exact full response by digest. Lines omit
the digest, revision and details. Request text and elapsed time are
outside these measurements.

| Request | Intent normal | Intent quiet | SEMAPRAX lines | Brief JSON | Full JSON |
| --- | ---: | ---: | ---: | ---: | ---: |
| List seven | 85 / 27 / 27 | — | 85 / 27 / 27 | 431 / 155 / 153 | 714 / 228 / 225 |
| `probe.four` | 79 / 28 / 28 | 42 / 16 / 16 | 16 / 5 / 5 | 351 / 135 / 133 | 512 / 169 / 166 |
| `probe.good` | 121 / 39 / 39 (two names) | — | 16 / 4 / 4 | 351 / 128 / 126 | 512 / 179 / 176 |
| `probe.nested` | 125 / 39 / 39 | 42 / 16 / 16 | 26 / 6 / 6 | 453 / 162 / 159 | 757 / 247 / 241 |
| Whole suite | 347 / 110 / 110 | 42 / 16 / 16 | — | — | 2037 / 626 / 611 |

Intent normal and quiet use JavaScript for execution here. Its quiet
summary gives counts without identities. SEMAPRAX's one-line failure
names the case and phase. A whole-suite count is still cheaper with
Intent. Its detailed multi-target run cost 311 / 318 tokens, including
the skip reasons. Neither aggregate is equivalent to seven full
interpreter results with fuel and revision metadata.

- **Discover then run once.** Listing plus `probe.four` costs 32 tokens
  with lines, 55 with Intent normal and 43 with Intent quiet on both
  tokenizers. Listing plus the failing case costs 33, 66 and 43.
  To pin the next request, start with the brief listing and spend
  160 / 158 tokens including the passing line. A line listing by itself
  cannot supply a revision.
- **Repeat a known pass.** Three `probe.four` responses after one
  discovery total 42 with lines, 111 with Intent normal and 75 with
  quiet. These are sums of observed response costs, with no speed claim.
- **Open the full failure.** Brief then full costs 409 / 400 tokens
  against 247 / 241 for requesting the full failure directly. Lines
  then full costs 253 / 247. For a cold pinned investigation, a brief
  listing, brief failure and full recovery total 564 / 553. A fresh
  full run of the entire suite costs 626 / 611. A brief is useful when
  many cases can be dismissed without opening them.

## Which tests support a contract?

The [coverage audit](../scripts/verification_audit/SUITE.md) uses a
separate generated module to distinguish passing events from independent
support. Seven test roots each assert a zero return. Their calls reach
the following providers, each with a postcondition.

| Root | Provider numbers |
| --- | --- |
| `check.a` | 1, 2, 3, 4 |
| `check.b` | 1, 2, 5 |
| `check.c` | 3, 4, 6 |
| `check.d` | 5 |
| `check.e` | 6 |
| `check.f` | 7 |
| `check.g` | 1, 2 |

Picking the largest root first takes at least four roots because 5, 6
and 7 then require separate calls. The exact minimum is **b, c, f**.
Removing f loses provider 7. When f fails after reaching that provider,
the trace still records the event while credited coverage falls to six.
Requiring two independent supporters leaves provider 7 below threshold
even in the all-passing run. Both controls return exit 3 in strict mode.

The full record costs 2,551 / 2,498 tokens. The replayed summary costs
129 / 126, about 95% less. The search accepts at most 16 explicit roots
and preserves only observed coverage under a fixed inventory. Distinct
tests can exercise different values at the same clause. Keep those
differences in mind before dropping any test from a regression run.

## OPT issues

- [#2066](https://github.com/wavect/semaprax/issues/2066) List actual project test identities without running the suite
- [#2067](https://github.com/wavect/semaprax/issues/2067) Execute exactly the named project tests selected by an agent
- [#2068](https://github.com/wavect/semaprax/issues/2068) Reject stale or ambiguous test requests before execution
- [#2069](https://github.com/wavect/semaprax/issues/2069) Keep per-case fuel and failure information on targeted reruns
- [#2070](https://github.com/wavect/semaprax/issues/2070) Prove test selection isolates an unselected failing main in regressions
- [#2071](https://github.com/wavect/semaprax/issues/2071) Measure contract execution for each passing test separately
- [#2072](https://github.com/wavect/semaprax/issues/2072) Prevent failed and incomplete tests from earning contract coverage
- [#2073](https://github.com/wavect/semaprax/issues/2073) Identify promises that depend on a single test
- [#2074](https://github.com/wavect/semaprax/issues/2074) Find the smallest rerun set preserving observed clause coverage
- [#2075](https://github.com/wavect/semaprax/issues/2075) Replay a compact test-coverage review against the checked module
- [#2076](https://github.com/wavect/semaprax/issues/2076) Locate contract failures from direct parameterized calls
- [#2077](https://github.com/wavect/semaprax/issues/2077) Identify the actual failing callee and its concrete inputs
- [#2078](https://github.com/wavect/semaprax/issues/2078) Return precise byte and UTF-16 spans for failed clauses
- [#2079](https://github.com/wavect/semaprax/issues/2079) Bind failure-site reports to source and exact execution inputs
- [#2080](https://github.com/wavect/semaprax/issues/2080) Exercise failure-site mapping with real interpreter regressions
- [#2081](https://github.com/wavect/semaprax/issues/2081) Compare real test discovery and case isolation with Intent
- [#2082](https://github.com/wavect/semaprax/issues/2082) Measure skipped, missing and stale test evidence
- [#2083](https://github.com/wavect/semaprax/issues/2083) Demonstrate an edit and exact failure localization on matched contracts
- [#2084](https://github.com/wavect/semaprax/issues/2084) Measure test rerun savings including the cost of discovery
- [#2085](https://github.com/wavect/semaprax/issues/2085) Publish a replayable third Intent study with local evidence
- [#2086](https://github.com/wavect/semaprax/issues/2086) Compress project test listings and rerun verdicts for agents
- [#2087](https://github.com/wavect/semaprax/issues/2087) Measure selected-case brief costs and full recovery on actual suites
- [#2088](https://github.com/wavect/semaprax/issues/2088) List checked project case IDs in a minimal line format
- [#2089](https://github.com/wavect/semaprax/issues/2089) Expose terse exact rerun statuses without masking failures
- [#2090](https://github.com/wavect/semaprax/issues/2090) Compare minimal listings and result lines directly against Intent output
