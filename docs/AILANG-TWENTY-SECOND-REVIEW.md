# AILANG XXII | Imported calls, callback choices and compact decisions

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

A gate can discard its input and still receive sensitive data. Conversely,
a gate can receive a harmless constant from a helper that discarded the
sensitive input. A check based only on call reachability or the gate's
return value cannot separate these cases. We tested both across a real
Project and a separate private callback module.

## What carries across a module boundary

We inspected the [development snapshot](https://github.com/sunholo-data/ailang/tree/d700516e5d1a1c5d26156fc66cadff4825f1daa9)
and exercised [v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0).
The release executable reported commit
[4d26ca1](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d).
The open [triage change](https://github.com/sunholo-data/ailang/pull/2858)
was unrelated to these checker cases.

1. **Resolve the symbol before asking about its policy.** AILANG carries a
   summary for each imported binding and a canonical name for diagnostics.
   [Import validation](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_imports.go#L12-L64)
   refuses unusable summaries. The [pipeline tests](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/pipeline/ifc_cross_module_test.go#L13-L78)
   include selective imports, renames and indirect effects. The history in
   [#2185](https://github.com/sunholo-data/ailang/pull/2185) and
   [#2187](https://github.com/sunholo-data/ailang/issues/2187) explains why
   imported signatures and inferred body requirements need separate tests.
2. **Carry obligations with a callable.** The original [function-value
   report](https://github.com/sunholo-data/ailang/issues/1719) describes how
   an alias could lose a sink constraint. AILANG now carries labels,
   callable alternatives and structured shapes in an
   [abstract value](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_callable.go#L11-L46).
   A choice must satisfy the requirements of every possible target.
3. **Choose the precision tradeoff explicitly.** For transparent functions,
   [the checker](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_check.go#L63-L71)
   joins argument labels into the result. This avoids body expansion at each
   use but retains the label of an ignored argument. At a conditional,
   [the result joins the alternatives](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_check.go#L281-L284).
   A label on the condition alone can disappear. [#2131](https://github.com/sunholo-data/ailang/issues/2131)
   discusses the implicit-flow distinction. [#2591](https://github.com/sunholo-data/ailang/issues/2591)
   separately asks about enabling egress checks on ordinary library sinks.
   Our comparison uses explicitly selected gates.
4. **Bound evidence as well as work.** AILANG documents a growing recursive
   summary that exhausted memory before the step cap. Its
   [analysis limits](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_analysis_limits.go#L5-L17)
   include a per-summary byte cap. SEMAPRAX refuses recursive expansion in
   this profile and limits projection, target sets, visits, witness steps,
   packet work and encoded reports independently.

## Twelve paired questions

Each AILANG probe ran `check --json` on an isolated three-file source set.
The SEMAPRAX side used one [Project](../benchmarks/cross-language-v1/ailang/ifc/linked-cases/project/semaprax.toml)
and one [callback module](../benchmarks/cross-language-v1/ailang/ifc/linked-cases/callbacks.spx).
We labeled an input slot in an external policy and selected an argument
boundary by stable ID. AILANG used a labeled string and a declared negative
refinement. SEMAPRAX used integers and booleans. The cases ask matching
dependency questions with different source languages and enforcement points.
No probe executed a subject program.

| Question at the selected sink | AILANG release | SEMAPRAX local policy |
|---|---|---|
| Renamed import receives sensitive data | Rejected | Denied, data |
| Transitive wrapper forwards sensitive data | Rejected | Denied, data |
| Direct alias receives sensitive data | Rejected | Denied, data |
| Higher-order helper invokes a sensitive sink | Rejected | Denied, data |
| Helper discards the sensitive argument before the sink | Rejected | No violation |
| Sensitive condition selects the value sent | Accepted | Denied, control |
| Sensitive condition chooses identity or constant before publication | Accepted | Denied, control |
| Five clean versions of the first five cases | All accepted | All clear |

The last two disputed decisions depend on the desired policy. A choice
between two public constants can encode one bit. A policy concerned only
with explicit copies can intentionally permit it. The SEMAPRAX reviewer
also flags identical branches under a sensitive condition and can report
infeasible paths. Its conservative choices do not establish noninterference.

## What changed in SEMAPRAX

The public Project graph records import and call edges but omits argument
expressions. [The adapter](../scripts/graph_review/linked_hir.rs) reads the
authenticated entry program and validates its linked HIR, retaining the
Project graph for source and module provenance. No concatenation, synthetic
imports or matching on source names is required. The reviewer binds each
application independently. Two calls of the same forwarding helper with
opposite arguments produce different source slots at the same inner site.

A private function value can move through a let, a helper argument and a
returned callback. A bare reference is recorded separately from an
invocation. A same-signature unused function stays out of the invocation
set. The reviewer carries the selector as control when applying a choice,
including when the chosen callee returns a constant. A guard also reaches
calls in a guarded branch or lazy right operand, then leaves scope.

## Response cost

We counted UTF-8 bytes and `o200k_base` tokens per complete stdout response
with tiktoken 0.12.0, including terminal newlines. The
[local measurement](../benchmarks/cross-language-v1/ailang/ifc/linked-local.json)
records per-case outcomes, receipt digests and tool pins. Two runs returned
identical measurement bytes on this host.

| Output for all twelve questions | Responses | Bytes | Tokens |
|---|---:|---:|---:|
| AILANG checker JSON | 12 | 3,434 | 991 |
| SEMAPRAX full receipts | 12 | 21,750 | 8,270 |
| SEMAPRAX individual briefs | 12 | 2,022 | 810 |
| SEMAPRAX full batch receipts | 2 | 12,276 | 3,809 |
| SEMAPRAX batch briefs | 2 | 596 | 254 |

One accepted AILANG check cost only 30 tokens. Individual SEMAPRAX briefs
carry a digest even on success. Grouping by checked subject amortized that
cost and reduced summary tokens by 68.6% against individual briefs. Each
batch keeps all six decisions, visit counts and affected slot/mode counts.
AILANG error JSON also contains guidance. Briefs require the original
ordered questions and access to full receipts for explanation. This measures
response traffic only. It excludes inputs, compilation, retrieval, latency
and model performance. Changing a local tool hash can change token counts.

## Evidence boundary

[Run the comparison](../benchmarks/cross-language-v1/ailang/ifc/README.md#linked-calls-and-callbacks)
or [review a policy](../scripts/graph_review/LINKED-REVIEW.md).
The [earlier filesystem reviewer](AILANG-TWENTY-FIRST-REVIEW.md) remains
separate. This batch covers explicitly labeled, acyclic, pure scalar
functions in the supported Project and private callback profiles. It adds
no language syntax or default compiler enforcement. AILANG retains broader
compiler-integrated support for labels on structured values, imported
interfaces and higher-order code. This work supplies no backend proof or
runtime information-flow guarantee.
