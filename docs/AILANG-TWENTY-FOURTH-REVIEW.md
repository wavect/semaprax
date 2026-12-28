# AILANG XXIV | Nested fields, guards and complete dependency matrices

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

What happens when a caller passes two copies of the same record type
and only one field in one copy is sensitive? The [earlier study](AILANG-TWENTY-THIRD-REVIEW.md)
handled flat values. Here we label `inner.private` and leave
`other.private` unlabelled. A checker that tracks just the last field ID
cannot distinguish the two paths.

## What changed upstream

On December 21, 2026 we checked the Darwin arm64 [AILANG v1.2.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
at [4d26ca1](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d).
The [four commits through development head d700516](https://github.com/sunholo-data/ailang/compare/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d...d700516e5d1a1c5d26156fc66cadff4825f1daa9)
left the information-flow checker files unchanged. The open [timing and
coverage PR](https://github.com/sunholo-data/ailang/pull/2858) concerns a
different workload. The questions in [#2131](https://github.com/sunholo-data/ailang/issues/2131)
and [#2591](https://github.com/sunholo-data/ailang/issues/2591) motivate
distinguishing control over a call from data carried into that call. Our
probes use pure functions and perform no real egress.

AILANG has two sources of precision. The [projection rule](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_check.go#L305-L321)
can recover the declared type of a nested field. At a call, the
[structural demand walker](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_param_bound_struct.go#L276-L327)
can match a known argument shape to individual positions, including
tuples, lists and constructors. Without a matching shape, a broader
label can reach the check. A [record update](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_param_bound_struct.go#L452-L474)
also retains the base label when installing a replacement field.
These rules suggest separate tests for projecting a leaf, passing a
whole record and reconstructing the same value at the call site.

## Twelve paired checks

The [AILANG programs](../benchmarks/cross-language-v1/ailang/ifc/nested.py)
use strings with an email label and a forbidden parameter position.
The [SEMAPRAX programs](../benchmarks/cross-language-v1/ailang/ifc/nested.spx)
use i64 values and an explicit policy over the corresponding argument
position. We compare dependency decisions. The systems use different
types and policy mechanisms. AILANG checks each standalone program.
SEMAPRAX checks twelve named roots of one module. Both drivers insist
on the expected decision and each rejection must be a flow diagnostic.

| Question | AILANG | SEMAPRAX |
| --- | --- | --- |
| Read inner private, directly or through a helper | Reject both | Deny both |
| Read inner public, directly or through a helper | Accept both | Clear both |
| Read the same field of the other record | Accept | Clear |
| Replace private with a constant and read it | Reject | Clear |
| Copy private into public and read it | Reject | Deny |
| Pass the intact record to a sink checking public | Reject | Clear |
| Rebuild the record before the same public check | Accept | Clear |
| Check private on the intact and rebuilt records | Reject both | Deny both |
| Call twice with public, then private | Reject | Deny once in two visits |

The two disagreements have different causes worth testing. Replacing a
value can remove a data dependency even though a label policy still
classifies its position as sensitive. Reconstructing the argument makes
the individual field expressions visible at the call site. AILANG accepted
the public sink after reconstruction. The [SEMAPRAX review](../scripts/graph_review/STRUCTURED-REVIEW.md)
preserved the distinction across both forms. Neither disagreement alone
establishes an AILANG bug.

## Executing the observations

The [interpreter driver](../benchmarks/cross-language-v1/ailang/ifc/nested_interpreter.py)
replaces constant-returning observers in private copies with functions that
return the selected argument or field. It varies one scalar between 0 and
1 and checks the static return prediction for each copy. For the repeated
call it observes the final argument. The overwritten field returned zero
both times. The public field at the intact argument boundary returned four
both times. Five further probes vary a tag, a guard or an unselected
sibling. The [34 observations](../benchmarks/cross-language-v1/ailang/ifc/nested-observations.json)
gave these results.

| Static prediction | Changed | Stayed equal |
| --- | ---: | ---: |
| Data | 6 | 0 |
| Control | 2 | 1 |
| None | 0 | 8 |

The conservative control finding concerns a public field preserved by both
branches. These finite samples cannot establish noninterference.

## What an agent pays

The [local capture](../benchmarks/cross-language-v1/ailang/ifc/nested-local.json)
counts UTF-8 output including the final LF with tiktoken 0.12.0 and
`o200k_base`. Both captures replayed byte for byte with the same tools.
The adapter was built from this review's Rust sources against the local
v0.11.0 library. The interpreter used the corresponding v0.11.0 CLI.
The optional v0.12.0 rebuild stopped under memory pressure. These results
carry the earlier compiler digests.
These numbers exclude source, tool invocation, latency and retrieval costs.

| Twelve decisions | Responses | Bytes | Tokens |
| --- | ---: | ---: | ---: |
| AILANG checker JSON | 12 | 3,905 | 1,176 |
| SEMAPRAX full reviews | 12 | 22,468 | 8,784 |
| SEMAPRAX briefs | 12 | 2,016 | 820 |
| SEMAPRAX full batch | 1 | 9,895 | 2,880 |
| SEMAPRAX batch brief | 1 | 439 | 195 |

An AILANG diagnostic includes guidance. A batch brief needs the original
ordered questions for interpretation. Its digest identifies the full
witnesses. The output sizes therefore answer a narrower question than
total agent cost.

The [matrix command](../scripts/graph_review/LINKED-MATRIX.md) also
checked all 36 input-output pairs on `nested.replace`. Nine sources
include the variant tag, all four possible payload leaves and the four
fields of a separate input. The command generated four questions. Its
policy took 31 tokens against 1,274 for the explicit batch. Compact
counts used 551 tokens against 3,983 for the full matrix. Both data
and control from the same input are visible on the first output.
[Replay instructions](../benchmarks/cross-language-v1/ailang/ifc/README.md#nested-field-checks)
include the sandboxed AILANG run and local interpreter experiment.

## Admission boundaries

- [#2539](https://github.com/wavect/semaprax/issues/2539) and
  [#2540](https://github.com/wavect/semaprax/issues/2540) cover up to
  eight levels of explicitly identified Copy data. The matrix checks
  validated HIR. A record containing a variant with a record payload
  reached static review here. The interpreter refused the enclosing
  helper and native layout refused the field with `SPX-H007`. The
  execution probes use nested records and a scalar-payload variant.
- [#2541](https://github.com/wavect/semaprax/issues/2541) originally tracked
  direct record-valued match arms. The [fifth follow-up](COMPARISON-FIFTH-FOLLOW-UP.md)
  corrected the earlier claim about all aggregates and exercised Copy
  variant results. The [sixth](COMPARISON-SIXTH-FOLLOW-UP.md) added direct
  flat Copy record results for ordinary by-value Copy variant matches.
  The nested `Outer` case continues to receive `SPX-T258`.
  This review tracks the supported form
  where a scalar match controls an aggregate-valued conditional.
  [#2542](https://github.com/wavect/semaprax/issues/2542) adds scalar
  literal groups, bindings, guards and fallback paths.
- [#2543](https://github.com/wavect/semaprax/issues/2543) and
  [#2544](https://github.com/wavect/semaprax/issues/2544) cover bounded
  signature expansion and compact replay. [#2545](https://github.com/wavect/semaprax/issues/2545)
  and [#2546](https://github.com/wavect/semaprax/issues/2546) cover the
  comparison and independent observations. AILANG retains broader
  compiler-integrated coverage. SEMAPRAX review remains opt-in, pure and
  acyclic. It neither grants execution authority nor proves machine code.
