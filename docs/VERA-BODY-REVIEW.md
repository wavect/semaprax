# Vera II | Does the implementation keep the original promise?

Status: Comparative review.

Audience: verification and contract tooling contributors.

[Continue to Vera III](VERA-CALL-REVIEW.md) for checked call chains,
concrete instances and contradictory requirements.

The [first study](VERA-REVIEW.md) exposed a blind spot. A contract
comparison accepted a constant-zero implementation of identity because
the declaration was unchanged. [Static body verification](../scripts/graph_review/BODY_PROOF.md)
now finds a failing input without a user-written test case. Use
`--baseline` to check both the candidate body and the contract change.

[Run the study](../benchmarks/cross-language-v1/vera/README.md#static-body-trial) · [Capture](../benchmarks/cross-language-v1/vera/body-local.json) · [Replay](../benchmarks/cross-language-v1/vera/body-replay.json)

## Three ways to break a repair

The baseline accepts any signed input and promises the same value back.
All three edits return zero. The first breaks the body. The second changes
the promise. The third changes who may call the function.

| Candidate | Vera body | SEMAPRAX body | Contract change | SEMAPRAX with baseline |
| --- | --- | --- | --- | --- |
| Identity | Verified | Proved | Compatible | Pass |
| Zero, same promise | E500 | Refuted at −1 | Compatible | Refuted |
| Zero, guarantee replaced by true | Verified | Proved | Allows 1 for input 0 | Refuted |
| Zero, only accepts 0 | Verified | Proved | Excludes −1 | Refuted |

The witness for a weaker guarantee describes a newly permitted output.
It does not say the candidate returned 1. In contrast, the body refutation
at −1 was reproduced on the checked interpreter. That distinction lets an
agent decide whether to repair the implementation or seek an explicit
change in requirements. The [Vera proposal](https://github.com/aallan/vera/issues/2062)
and [roadmap PR](https://github.com/aallan/vera/pull/2063) address contract
strength. The comparison column uses SEMAPRAX only. The first study
records the released Vera command's response to `--against`.

## Beyond identity

Both tools proved the declared guarantee `result >= x` for a function
that returns the greater of zero and its argument. Both rejected a version
that reversed the two branches. SEMAPRAX replayed the violation at 4.
The guarantee alone also admits many functions other than the intended
maximum. In particular a constant maximum signed integer satisfies the
inequality for every `i64`. A precise specification would constrain the
returned value to one of the two operands as well.

For a separate SEMAPRAX case, adding one overflows at
`9223372036854775807`. The solver found that input, the interpreter
reported addition overflow and the postcondition remained blocked. A
failure before the first guarantee must never count as a checked
guarantee. Arithmetic is excluded from the paired totals.

## Lessons from the upstream implementation

The repeat inspection found the same [development commit](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae)
and [v0.2.11 release](https://github.com/aallan/vera/releases/tag/v0.2.11).
The open queue comprised 100 issues and eight PRs. This pass followed
the verifier through premise checks, arithmetic encoding, counterexamples
and evidence aggregation. It used the release wheel for execution.

- **An empty input domain can prove any implication.** Vera's
  [premise diagnostics](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L6527-L6574)
  distinguish contradictions from uncertainty. SEMAPRAX requests an
  actual satisfying argument tuple before proving the body. Even a
  zero-argument function has a domain row. Contradictions and unanswered
  queries leave the function incomplete.
- **Arithmetic semantics belong in the proof.** Vera's
  [integer encoding](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/smt.py#L2491-L2515)
  corrects for Z3 integer division rounding on negative operands.
  SEMAPRAX uses signed bit-vector division and remainder and a separate
  safety condition. For `−7 / 3` the quotient is −2 and the remainder is −1.
  Widening before comparing a result with its signed 64-bit representation
  catches overflow that a wrapped equality could hide.
- **Keep every obligation visible.** Vera's
  [generic aggregation](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L3834-L3858)
  preserves the worst observed result at a shared source site.
  [Issue #1993](https://github.com/aallan/vera/issues/1993) asks how to
  treat obligations that lack a static proof and a runtime guard.
  SEMAPRAX retains ordered rows across all checked functions, including
  unreachable helpers. Unsupported expressions, missing guarantees and
  solver uncertainty cannot produce a positive module decision. The
  checker makes no runtime fallback claim.
- **Check the selected failure.** Vera
  [records counterexamples with violations](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L5420-L5449).
  SEMAPRAX separately binds the interpreter's actual failure and the
  ordered trace to a stable function and exact clause. An earlier fault,
  a dropped event or a different clause invalidates the observation.
  [Vera's guard reconciliation](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/reconcile.py#L1-L28)
  answers a further question about emitted runtime checks. The new
  SEMAPRAX checker stops at the graph and interpreter.
- **Keep expensive work out of ordinary editing.** [PR #2057](https://github.com/aallan/vera/pull/2057)
  proposes separating Vera verification latency from editor queries.
  SEMAPRAX's checker runs explicitly. It has no editor background task,
  shared solver state between commands or implicit source discovery.
  The cost is a fresh check and solver startup on every command.
  [PR #2066](https://github.com/aallan/vera/pull/2066) illustrates why
  any future cache needs to preserve the exact source layout that
  diagnostics and trace locations refer to.

## What the token measurements cover

Counts below include each language's entire source file or actual JSON
reply. Response pairs use `cl100k_base` then `o200k_base`. Both tokenizers
gave the same source counts. The six cases have no runtime fallback or
assumptions reported by Vera. The two incorrect cases each have a
violated guarantee and one proved requirement. SEMAPRAX includes an
additional checked entry point.

| Candidate | Vera source | SEMAPRAX source | Vera JSON | SEMAPRAX full | SEMAPRAX compact |
| --- | ---: | ---: | ---: | ---: | ---: |
| Identity | 37 | 61 | 279 / 279 | 1,237 / 1,249 | 167 / 167 |
| Wrong body | 35 | 62 | 511 / 511 | 1,429 / 1,448 | 173 / 174 |
| Relaxed guarantee | 28 | 60 | 273 / 273 | 1,249 / 1,258 | 167 / 167 |
| Restricted input | 41 | 65 | 284 / 284 | 1,248 / 1,260 | 168 / 167 |
| Correct branches | 52 | 72 | 279 / 279 | 1,248 / 1,258 | 167 / 167 |
| Reversed branches | 52 | 72 | 508 / 508 | 1,431 / 1,448 | 172 / 172 |
| **Total** | **245** | **392** | **2,134 / 2,134** | **7,842 / 7,921** | **1,014 / 1,014** |

Compact output saved **87.1% / 87.2%** versus the full SEMAPRAX
replies. Source plus one compact reply totaled **1,406 tokens** versus
**2,379** for Vera's source plus verifier JSON, **40.9% fewer** for
these fixtures. Vera's inputs were shorter. SEMAPRAX's full output
cost more. Compact SEMAPRAX omits detailed diagnostic prose, tool
fingerprints and replay records. Its receipt digest identifies the full
report. The two formats serve different uses.

These totals exclude prompts, startup, internal compiler traffic, the
overflow case and the extra baseline runs. The combined baseline reports
alone cost 9,416 / 9,599 tokens across four cases. Full evidence is
expensive. The release comparison measures neither model repair success
nor latency. All observations are local to one host and toolchain.

## Why a guarded division initially remained open

The first lowering of `if x == 0 { 0 } else { 0 / x }` established body
safety but the solver returned unknown for `ensures result == 0`.
For a defined division or remainder with a literal zero dividend, the
result is zero. The [lowerer](../scripts/graph_review/body_terms.py)
now uses that identity while keeping operand safety and the zero-divisor
test. It still rejects division by zero and a divisor expression that
overflows. The original CLI regression passed with the same timeout and
resource budget. An unused `let y = x + 1` still fails on the maximum
signed argument, even when the tail expression is zero.

## Branch evidence

| Layer | OPT issues | What to inspect |
| --- | --- | --- |
| [Graph lowering](../scripts/graph_review/body_terms.py) | [#1562](https://github.com/wavect/semaprax/issues/1562) [#1563](https://github.com/wavect/semaprax/issues/1563) [#1564](https://github.com/wavect/semaprax/issues/1564) | Signed arithmetic, scoped bindings and conditional evaluation |
| [Solver queries](../scripts/graph_review/body_proof.py) | [#1565](https://github.com/wavect/semaprax/issues/1565) [#1566](https://github.com/wavect/semaprax/issues/1566) [#1567](https://github.com/wavect/semaprax/issues/1567) | Reachable domains, checked bodies, blocked and unanswered obligations |
| [Module reports](../scripts/graph_review/prove_body.py) | [#1568](https://github.com/wavect/semaprax/issues/1568) [#1569](https://github.com/wavect/semaprax/issues/1569) [#1573](https://github.com/wavect/semaprax/issues/1573) [#1574](https://github.com/wavect/semaprax/issues/1574) | Complete inventory, exact regeneration, reference comparison and compact rows |
| [Witness replay](../scripts/graph_review/body_replay.py) | [#1570](https://github.com/wavect/semaprax/issues/1570) [#1571](https://github.com/wavect/semaprax/issues/1571) | Interpreter outcome, private trace caller and exact clause identity |
| [Paired study](../benchmarks/cross-language-v1/vera/body_trial.py) | [#1572](https://github.com/wavect/semaprax/issues/1572) [#1575](https://github.com/wavect/semaprax/issues/1575) [#1577](https://github.com/wavect/semaprax/issues/1577) | Branches, integer boundary, token costs and cross-run stability |
| This review | [#1576](https://github.com/wavect/semaprax/issues/1576) | Reproduction, scope and trust |

Six lowering tests, seven solver tests, three replay controls, eleven live
CLI tests and five study controls passed. Two independent captures were
byte-identical. Each runs both languages twice and checks the repair
decisions separately. The source-record refresh was checked following
the documentation updates. All checks ran serially under local memory
monitoring. The full quality gate and the changed route were excluded.

The [profile limits](../scripts/graph_review/BODY_PROOF.md#limits-and-trust)
are significant. This covers call-free pure scalar bodies under trusted
graph translation and a trusted Z3 installation. Vera's generic and
refinement verification extends beyond these fixtures. No independent
machine-code certificate, runtime guard audit or overall language ranking
follows from this study.
