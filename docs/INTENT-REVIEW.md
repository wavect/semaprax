# Intent on contract coverage, repair and evidence

Status: Comparative review.

Audience: language, compiler and editor contributors.

21 December 2026 · [Reproduce the study](../benchmarks/cross-language-v1/intent/README.md) · [Raw observations](../benchmarks/cross-language-v1/intent/intent.json)

A function promised to advance by one and returned its input. The default
SEMAPRAX property checker filtered out all 64 candidates. Intent's verifier
gave the same summary before and after the repair. Guided search now finds
the failing input on its first attempt, identifies the second postcondition
and checks every admitted input after the fix.

The more consequential case was a function with contradictory guards.
[Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md) reported all four clauses verified. No
caller could satisfy both guards. SEMAPRAX now reports `empty_domain`
and refuses strict success. A reviewer can distinguish a working repair
from one that makes the function impossible to call.

## What the two tools observed

The paired [Intent](../benchmarks/cross-language-v1/intent/step.intent) and
[SEMAPRAX](../benchmarks/cross-language-v1/intent/step.spx) functions take
an integer between 40001 and 40003 inclusive. They promise both
`result >= x` and `result == x + 1`. Each row runs Intent's Go compiler,
Z3 verification, test generation and emitted JavaScript in Node, and the
SEMAPRAX debug compiler with its checked interpreter. The last column
reports what both executions did on the fixed call at 40002.

| Change | Intent verified / unverified | Intent generated loop bounds | SEMAPRAX guided search | Call at 40002 |
| --- | --- | --- | --- | --- |
| Return `x` | 2 / 2 | 40001–40003 | Fails clause 1 at 40001, result 40001 | Postcondition failure |
| Return `x + 1` | 2 / 2 | 40001–40003 | Passes all 3 | Returns 40003 |
| Lower the ceiling to 40000 | 4 / 0 | 40001–40011 | Empty, no attempts | Precondition failure |
| Exclude 40002 | 3 / 2 | 40001–40003 | Passes both remaining inputs | Precondition failure |
| Add wider bounds last | 4 / 2 | 39998–40005 | Passes the same 3 | Returns 40003 |

The [SMT translation](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/verify/smt.go#L13-L69) for this
standalone function declares a result independently of the body.
It checks each precondition for satisfiability separately, then checks
whether the combined assumptions permit a violation of each postcondition.
Either bound can hold in isolation. Together the contradictory bounds
make every violation impossible. The process exited successfully for
that row and exited 1 for both the original and the repair.

The [constraint collector](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/testgen/constraints.go#L128-L144)
can replace a tighter bound with a later one. The [range generator](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/testgen/intentgen.go#L256-L272)
widens an inverted interval by ten. The emitted [guard rejection](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/testgen/intentgen.go#L289-L299)
can continue before incrementing the loop variable, so a rejected
candidate could repeat indefinitely. We inspected generated text without
running those loops. The runtime column comes from the original programs.

## How to reproduce a repair

From the checkout, with a matching compiler on PATH, run the faulty fixture.

```sh
file=benchmarks/cross-language-v1/intent/step.spx
semaprax properties "$file" --guided steps.step --brief --strict
```

Exit 3 identifies the counterexample. To inspect the full receipt,
pass its `evidence` value to `--expand` in place of `--brief` before
editing. A changed input cannot retrieve the old report by that digest.
Apply the one-expression repair in a scratch copy and repeat the check.
Exit 0 requires a nonempty complete check with postconditions. The empty
case exits 4.

[Guided search](PROPERTY-GUIDED-V1.md) intersects recognized integer
and Boolean constraints, removes excluded values and respects the finite
product budget. Other guards still run under checked evaluation. Large
domains get deterministic samples. Reports preserve runtime failures,
filtering, reduction work and the first violated clause. Sampling cannot
earn strict success. Even complete coverage here applies only to the
bounded interpreter check. The experiment establishes no general theorem
about generated machine code.

## How much context to request

These are output tokens per invocation measured with `o200k_base`,
including the final newline. Intent's verifier emits a clause summary,
its generator emits a program and SEMAPRAX returns execution evidence.
Their contents serve different purposes.

| Case | Intent verify | Intent test-gen | SEMAPRAX full | SEMAPRAX brief |
| --- | ---: | ---: | ---: | ---: |
| Faulty | 134 | 176 | 295 | 108 |
| Repaired | 134 | 176 | 221 | 85 |
| Empty | 108 | 176 | 214 | 77 |
| Excluded value | 146 | 190 | 229 | 84 |
| Wider bounds | 158 | 204 | 229 | 83 |
| **Total** | **680** | **922** | **1188** | **437** |

Brief responses saved 63.2% across the five checks. With `cl100k_base`
the same outputs cost 430 versus 1165 tokens. Asking for full evidence
only on the fault cost 437 + 295 = 732 output tokens with `o200k_base`,
38.4% below always requesting full evidence. That strategy requires six
invocations. Expanding everything costs 1625 tokens and ten invocations.
For a complete audit, request full reports directly. These totals exclude
command input, computation and latency. The original source files cost
112 and 77 tokens respectively, but the Intent file includes a goal block
and explicit output. The SEMAPRAX project goal lives in a separate input.

## What a goal should establish

Intent makes the purpose of the function visible beside its implementation.
Its [checker](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/checker/intent.go#L17-L75) resolves references
such as `step.ensures`. Its [report](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/verify/report.go#L33-L85)
rolls up the weakest status in that group. That is useful for a short
summary. A reviewer still needs to know which individual promises were
claimed, whether the source changed and which evidence was required.

[Project goals](REQUIREMENT-TRACEABILITY-V1.md#project-goals) start from
`--goal-catalog`. Each selector carries a stable declaration ID, clause
kind, zero-based ordinal and minimum evidence class. The compiler derives
current evidence from the checked project. The live review exercised four
different decisions on the same pair of preconditions and postconditions.

| Review | Result of `--goals --strict` |
| --- | --- |
| All four selectors require `runtime_guarded` | Pass |
| Remove one selector | Three links satisfied, one uncovered obligation, fail |
| Require `compiler_proved` | Four insufficient links, fail |
| Edit the provider body | Four stale links, fail |

A goal title describes human intent. Successful review establishes
coverage at the requested evidence level. It cannot certify that prose
fully captures the intended behavior.

## Navigate to the promise before editing

Intent's [hover](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/hover.go) presents signatures and
contracts. Its [save-time verifier](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/verify.go#L13-L39)
depends on Z3 and can place an unverified result at the start of the file.
For a caller in another module the useful location is the provider's
specific clause, in the same revision as the call.

The SEMAPRAX [project editor](EDITOR-PROJECT-CONTRACTS.md) now supports
host-enabled `--project-contracts`. Hover shows the checked provider
signature and distinguishes checking from proof. `semaprax/contract`
lets an agent follow a selected clause with revision and range checks.
Tests cover open edits, rejected snapshots and UTF-8 to UTF-16 positions.
The study replays prior Thera editor observations with this adapter.
The Intent editor comparison is based on source inspection.

## Scope of the comparison

Intent's proposals for [repair](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0046-counterexample-driven-repair.md),
[contract integrity](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0047-contract-integrity.md),
[trust manifests](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0048-verification-trust-manifest.md)
and [agent interfaces](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0049-agent-interface.md)
describe research directions. We counted only observed behavior in the
tables.

### Reproducibility and deployment

Intent's accepted [bootstrap design](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0063-javascript-wasi-bootstrap.md)
compares stage-three formatter, checker, linter and compiler artifacts
with stage-one builds. Its JavaScript path emits from shared IR. The
WASI command path goes through Rust and its standard library, while
the bare Wasm emitter exposes functions and memory with a smaller set
of supported constructs. Each path has different runtime dependencies.
A reproducible bootstrap can still reproduce a compiler bug. Our
two-run check asks whether the same tools return the same observations
and pins the exact tools separately. It does not rebuild a compiler
from its own output.

The [Intent registry](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0062-versioned-http-package-registry.md)
separates acquiring an archive from checking a cached or vendored tree.
Its lock records both archive and tree digests. The same separation
matters for an agent following a project reference. An editor request
uses only source admitted through the selected project. Missing evidence
does not authorize fetching a package, installing a solver or executing
a provider.

Self-hosting, entity state, old values, package distribution and bare
Wasm embedding need different workloads. These five small cases cannot
rank entire languages, execution speed or backend correctness.

## OPT issues

- [#2022](https://github.com/wavect/semaprax/issues/2022) Infer narrow property domains from checked preconditions
- [#2023](https://github.com/wavect/semaprax/issues/2023) Cover finite products and sample large domains deterministically
- [#2024](https://github.com/wavect/semaprax/issues/2024) Replay and reduce counterexamples from guided property checks
- [#2025](https://github.com/wavect/semaprax/issues/2025) Expose guided properties and exact replay through the installed compiler
- [#2026](https://github.com/wavect/semaprax/issues/2026) Guard property coverage against narrow and contradictory inputs
- [#2027](https://github.com/wavect/semaprax/issues/2027) Bind project goals to individual contract clauses
- [#2028](https://github.com/wavect/semaprax/issues/2028) Derive goal evidence from the authenticated project
- [#2029](https://github.com/wavect/semaprax/issues/2029) Reject stale project goals and insufficient assurance
- [#2030](https://github.com/wavect/semaprax/issues/2030) Surface unclaimed contract obligations and enforce strict review
- [#2031](https://github.com/wavect/semaprax/issues/2031) Bootstrap a revision-bound goal catalog
- [#2032](https://github.com/wavect/semaprax/issues/2032) Publish exact contract ranges for project editors
- [#2033](https://github.com/wavect/semaprax/issues/2033) Validate contract inventories against authenticated editor sources
- [#2034](https://github.com/wavect/semaprax/issues/2034) Show verified project signatures and contract clauses on hover
- [#2035](https://github.com/wavect/semaprax/issues/2035) Expose revision-bound project contract navigation to agents
- [#2036](https://github.com/wavect/semaprax/issues/2036) Test contract navigation through edits and rejected snapshots
- [#2037](https://github.com/wavect/semaprax/issues/2037) Run comparable contract checks with pinned Intent and SEMAPRAX
- [#2038](https://github.com/wavect/semaprax/issues/2038) Measure a genuine narrow-domain repair loop
- [#2039](https://github.com/wavect/semaprax/issues/2039) Check vacuity and coverage when contracts disagree
- [#2040](https://github.com/wavect/semaprax/issues/2040) Compare clause-level coverage with verified_by aggregation
- [#2041](https://github.com/wavect/semaprax/issues/2041) Measure token cost and execution behavior across the repair
- [#2042](https://github.com/wavect/semaprax/issues/2042) Publish reproducible Intent results and preserve previous editor evidence
- [#2043](https://github.com/wavect/semaprax/issues/2043) Give agents a compact guided property verdict
- [#2044](https://github.com/wavect/semaprax/issues/2044) Reopen complete property evidence by exact digest
- [#2045](https://github.com/wavect/semaprax/issues/2045) Measure brief verdicts including full recovery overhead
