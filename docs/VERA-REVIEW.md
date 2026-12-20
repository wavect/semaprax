# Vera I | Can a repair pass by changing the promise?

Status: Comparative review.

Audience: verification and contract tooling contributors.

Yes. On the released Vera verifier, a constant-zero implementation of
identity failed with `E500`. It verified after replacing the postcondition
with true or restricting the input to zero. Each edit changed the
specification. The new SEMAPRAX comparison caught both edits. A separate
interpreter trial caught the wrong implementation for input 2 under
the original promise.

[Reproduce the experiment](../benchmarks/cross-language-v1/vera/README.md) · [Review two revisions](../scripts/graph_review/AGAINST.md) · [Threat model](../scripts/graph_review/THREAT_MODEL.md)

[Vera II](VERA-BODY-REVIEW.md) follows up with a static body check,
interpreter replay of counterexamples and a combined baseline decision.
The measurements below describe the original contract comparison.

## Three complementary checks

| Candidate | Vera v0.2.11 `verify` | SEMAPRAX contract review | Evidence |
| --- | --- | --- | --- |
| Identity with `result == x` | Two Tier 1 obligations verified | Compatible | Both declarations specify the same relation. |
| Return 0, same promise | `E500` | Compatible | Only the body changed. The SEMAPRAX interpreter reported postcondition failure on 2. |
| Return 0, `ensures true` | Two Tier 1 obligations verified | Breaking | For input 0 the contract now allows 1. This is a logical witness, independent of the actual return. |
| Return 0, `requires x == 0` | Two Tier 1 obligations verified | Breaking | Input −1 was legal before and is now excluded. |

Vera's static body check is a concrete advantage here. Checking the
relations alone cannot find a broken implementation. In the other
direction, successful verification against each revision's own contract
cannot establish that the edited specification preserves callers'
expectations. Vera v0.2.11 returned `E901` for `verify --against`.
[Issue #2062](https://github.com/aallan/vera/issues/2062) proposes this
operation and [PR #2063](https://github.com/aallan/vera/pull/2063)
put it on a proposed roadmap. Neither is counted as a released feature.

The [wrong-body trials](../scripts/graph_review/BREAK_BODY.md) changed
only `x` to a constant in isolated copies of a canonical SEMAPRAX function.
With `ensures result == x`, the zero mutant agreed at 0 and failed at 2.
With `ensures true` it agreed at 0 and returned a different value at 2.
The one mutant failed both samples under the original guarantee and
returned different values under the relaxed guarantee. The negative-one
candidate changed checked metadata outside the allowed body difference.
The runner classified it as invalid in both trials and made no detection
claim. This also shows why the sample choice matters. Testing only zero
would miss the zero mutant.

## What Vera contributes

We inspected the [development snapshot](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae),
the [released compiler](https://github.com/aallan/vera/releases/tag/v0.2.11)
and an open queue of 100 issues and eight PRs. The snapshot was 57 commits
ahead of the release. All executions here use the verified release wheel.
Open reports describe questions or observations at particular revisions.
Only the four contract cases and the flag probe were reproduced locally.

| Area | Finding and practical consequence |
| --- | --- |
| Source design | [Vera's language overview](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/PYPI_README.md) uses typed positional slots and mandatory contracts. [#181](https://github.com/aallan/vera/issues/181) describes slot shifts when adding same-typed parameters. SEMAPRAX keeps names for reading, joins functions by persistent ID and aligns parameter types by position. This catches many interface changes but cannot detect a semantic reorder of indistinguishable slots without a distinguishing contract. |
| Verification | Vera builds a [shared obligation table](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/obligations/table.py#L1-L28). [#1993](https://github.com/aallan/vera/issues/1993) discusses obligations without proof or runtime guards. SEMAPRAX records incomplete analysis separately from breaks and checks disconnected declarations. A missing result or empty domain cannot justify a successful implication. |
| Repair guidance | The [verifier](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L4085-L4124) and [#1992](https://github.com/aallan/vera/issues/1992) illustrate why diagnostic fixes deserve review. The live `E500` message offered a body fix and conditional specification repairs. The new [agent guidance](../AGENTS.md#preserving-contract-intent) requires preserving task intent and reporting remaining obligations. |
| Effects and imports | [Effect-row unification](https://github.com/aallan/vera/issues/294) and [import validation](https://github.com/aallan/vera/issues/2050) are different compatibility problems. We flag declared effect expansion, preserve removals for review, and withhold logical compatibility for effectful functions. This single-module tool does not resolve packages or compare effect handlers. |
| Runtime and representation | [#2028](https://github.com/aallan/vera/issues/2028) reports CLI input grammar drift. [#1876](https://github.com/aallan/vera/issues/1876) describes low-level rendering of structured values. Mutation trials check canonical typed inputs and interpreter envelopes, including source, function and arguments. Only scalar outcomes are admitted. |
| Scalability | [#2046](https://github.com/aallan/vera/issues/2046) concerns memory during Wasm lowering and [#1912](https://github.com/aallan/vera/issues/1912) concerns deep expressions. The new review limits source bytes, checked graph size, expression count, valuation work and output. These limits cover the review process. They do not measure backend memory or fix native compiler scaling. |
| Editor and latency | [PR #2057](https://github.com/aallan/vera/pull/2057) separates editing from solver latency. [PR #2066](https://github.com/aallan/vera/pull/2066) proposes library parsing reuse. SEMAPRAX compiles each snapshot once per module review and keeps this optional operation off the editor request path. Replay deliberately regenerates both graphs. No warm-editor latency comparison was made. |
| Evaluation | [#1893](https://github.com/aallan/vera/issues/1893) addresses agents optimizing against their validators. [#1941](https://github.com/aallan/vera/issues/1941) raises mutation test selection gaps. We expose the full function inventory and every candidate disposition. Manual input selection and bounded generator coverage still limit the evidence. |


### Following an obligation from source to execution

Vera's [binder inventory](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/binders.py#L1-L20)
captures places where a new typed value enters scope, including pattern
bindings and handler payloads. Its [guard reconciliation](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/reconcile.py#L1-L26)
matches a verifier obligation to a generated runtime check using their
shared row identity. Counting checks would miss a duplicate check at
one site and an omitted check at another. The distinction matters for
SEMAPRAX too. The new comparison joins by function ID and reports
each clause separately. A [verification audit](../scripts/verification_audit/README.md)
can add interpreter results. Neither establishes that the backend emitted
a guard for each obligation. Vera's mechanism gives stronger evidence on
that specific question. None of our four Vera fixtures needed a runtime
guard, so they cannot measure this mechanism.

A similar distinction applies across files. Vera's [disclosure manifests](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/disclosure.py#L1-L30)
propagate which imported functions have unresolved facts without merging
an entire library's verification report into each caller. In SEMAPRAX
the editor can resolve a provider and follow a local callback, but that
identity proves nothing about the provider's postconditions. A comparison
with an unsupported callable cannot silently inherit a successful result.
Vera's [shared lowering rules](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/lowering.py#L1-L25)
also move failures closer to the source by checking what the backend can
represent before generation. The trial compares declarations and uses the
interpreter. It makes no native or Wasm equivalence claim.

### What fits in an agent request

[Vera #523](https://github.com/aallan/vera/issues/523) asks for project
context under a token budget. SEMAPRAX already has a [bounded context
query](AGENT-CONTEXT-V1.md#envelope-and-budgets) for following a single
declaration. It records omitted facts and a resume point. That design
would be misleading for a module verdict if an omitted declaration
contained the only breaking change. The new compact review keeps a row
for every declaration and refuses an insufficient output budget.
Use the context query for exploration and the complete comparison for
an acceptance decision. A byte ceiling and the measured tokenizer charges
below address different costs.

## Token cost of the four cases

These are exact JSON response token counts for one pass, including the
trailing newline. Each pair uses `cl100k_base` then `o200k_base`.
The [captures](../benchmarks/cross-language-v1/vera/local.json) include
source hashes, byte counts and the separate unsupported-option probe.

| Candidate | Vera verify | SEMAPRAX full comparison | SEMAPRAX compact comparison |
| --- | ---: | ---: | ---: |
| Identity | 279 / 279 | 1,505 / 1,537 | 174 / 175 |
| Wrong body | 511 / 511 | 1,511 / 1,542 | 171 / 172 |
| Relaxed guarantee | 273 / 273 | 1,821 / 1,860 | 220 / 223 |
| Restricted input | 284 / 284 | 1,823 / 1,872 | 210 / 214 |
| **Total** | **1,347 / 1,347** | **6,660 / 6,811** | **775 / 784** |

Compact output saved **88.4% / 88.5%** relative to the full SEMAPRAX
reports. Use compact output to identify findings. Keep the full receipt
for replay and clause witnesses. The shorter output does not imply
a lower end-to-end repair cost. The single Vera files cost 37, 35, 28
and 41 tokens on both tokenizers. The SEMAPRAX candidate files cost
61, 62, 60 and 65, including the entry point, plus a 61-token baseline
per independent comparison. Full-file resubmission therefore costs
more in SEMAPRAX. The measurements exclude prompts, internal tool
traffic and the separate body trials. The two commands answer different
questions and these four tiny fixtures cannot establish general language
or performance rankings.

## When to use each check

Run the [ordinary checker](AGENT-QUICK-REFERENCE.md) on the proposed
program. For a change intended to preserve behavior, select an independently
reviewed baseline and run [against.py](../scripts/graph_review/AGAINST.md)
on both files. Investigate any removed input or newly permitted result
before accepting the change. Use `--require-unique` only for deterministic
specifications. Then run [break_body.py](../scripts/graph_review/BREAK_BODY.md)
on the unchanged reference with cases that include ordinary and boundary
values. Review survivors and refused candidates separately.

The comparison supports up to four `i64` or `bool` parameters and one
scalar result in its pure order fragment. Constants and interval boundaries
partition the domain. Enough representatives from each interval preserve
every possible ordering of the inputs and results, including the two
results used to disprove uniqueness. See the [argument and work limits](../scripts/graph_review/AGAINST.md#finite-analysis-over-the-full-scalar-order-domain).
Arithmetic, higher-order contracts and unbounded recursive reasoning fall
outside this comparison. An incomplete report leaves questions open even if
a separate breaking change already decides the exit status.

### Reproduce a single breaking change

From the repository root, set `SPX` to an absolute path to the trusted
compiler and `TMPDIR` to private scratch space. This uses the exact
benchmark sources. The child exits with 3 and the compact report contains
`added_result` with `args: [0]` and `result: 1`.

```sh
python3 -I -B - "$SPX" <<'PY'
from pathlib import Path
import runpy, subprocess, sys, tempfile
fixtures = runpy.run_path("benchmarks/cross-language-v1/vera/measure.py")["fixtures"]
cases = fixtures("semaprax")
with tempfile.TemporaryDirectory() as work:
    old, new = Path(work) / "old.spx", Path(work) / "new.spx"
    old.write_bytes(cases["identity"])
    new.write_bytes(cases["relaxed_post"])
    review = subprocess.run([
        sys.executable, "-I", "-B", "scripts/graph_review/against.py",
        "--compiler", sys.argv[1], "--before", old, "--after", new,
        "--compact", "--max-bytes", "4096",
    ])
    if review.returncode != 3:
        raise SystemExit("expected a breaking change")
PY
```

## Implementation and evidence

| Work | OPT issues |
| --- | --- |
| Join both complete module inventories, compare interfaces and effects | [#1545](https://github.com/wavect/semaprax/issues/1545) [#1546](https://github.com/wavect/semaprax/issues/1546) [#1547](https://github.com/wavect/semaprax/issues/1547) |
| Check substitutability, feasibility, multiple results and individual clauses | [#1548](https://github.com/wavect/semaprax/issues/1548) [#1549](https://github.com/wavect/semaprax/issues/1549) [#1550](https://github.com/wavect/semaprax/issues/1550) [#1551](https://github.com/wavect/semaprax/issues/1551) |
| Distinguish broken and inconclusive reviews, bind evidence and compact it | [#1552](https://github.com/wavect/semaprax/issues/1552) [#1553](https://github.com/wavect/semaprax/issues/1553) [#1554](https://github.com/wavect/semaprax/issues/1554) |
| Generate, classify and replay body changes | [#1555](https://github.com/wavect/semaprax/issues/1555) [#1556](https://github.com/wavect/semaprax/issues/1556) [#1557](https://github.com/wavect/semaprax/issues/1557) |
| Run both languages, measure transcripts, document trust and publish findings | [#1558](https://github.com/wavect/semaprax/issues/1558) [#1559](https://github.com/wavect/semaprax/issues/1559) [#1560](https://github.com/wavect/semaprax/issues/1560) [#1561](https://github.com/wavect/semaprax/issues/1561) |

The focused review checks covered 12 module comparisons, five strength
tests, 12 order tests, five API tests, five mutation tests, four body
trial tests and three benchmark controls. The benchmark repeats the
actual verifier and comparison commands twice per capture. The two
independent [captures](../benchmarks/cross-language-v1/vera/README.md)
were byte-identical on this host.

## Compiler follow-up

The earlier [AILANG XV](AILANG-FIFTEENTH-REVIEW.md) and
[AILANG XVI](AILANG-SIXTEENTH-REVIEW.md) captures used a direct-call
compiler. They remain historical. The new build at
[f7ea1a9e0](https://github.com/wavect/semaprax/commit/f7ea1a9e0de391579326bc0d359e802043252c6e)
also exercises the optional [module review](EDITOR-CALL-SITES-V1.md#module-review-and-checked-rename).

An imported function assigned to an immutable local previously produced
`SPX-G173`. Resolution recorded a dependency at the initializer while
the independent source check counted only calls. The source check now
reconstructs that dependency at the original statement ordinal. A
parameter or previous local can shadow an import. The initializer still
sees its preceding scope. This profile covers direct immutable imported
bindings in the outer function body. Computed targets and closures stay
outside it. Call hierarchy counts invocations separately from references.

- [#1515](https://github.com/wavect/semaprax/issues/1515) [#1516](https://github.com/wavect/semaprax/issues/1516) [#1517](https://github.com/wavect/semaprax/issues/1517) cover the request and its exact digest,
  diagnostic locations and callback identity. The `projections` harness
  passed 10 `check_batch_session_` tests, including all three review
  regressions, and 33 `editor_buffer_` tests.
- [#1518](https://github.com/wavect/semaprax/issues/1518) [#1519](https://github.com/wavect/semaprax/issues/1519) cover navigation and mapped diagnostic recovery.
  All 104 `scripts/editor_lsp` tests passed with `SPX` set to the rebuilt
  executable, including `test_review_group_callbacks`.

The workspace source-boundary test exposed stale fingerprints for
earlier branch edits. After [regenerating them](https://github.com/wavect/semaprax/commit/3268e566b39d02aba192bfeedc520c42d510e047),
the independent historical check also needed the original test file for
its byte offsets. It authenticates the live source, verifies the archived
member and then reconstructs its predecessor. The source refresh check,
the workspace boundary test and all four `merged_projection::tests::`
cases passed. The compiler binary after this refresh was byte-identical
to the one used for both Vera captures.

These were serial, monitored local checks. The full quality gate and the
changed route were excluded. No release status or backend proof changes.
