# AILANG XXV | Can an imported helper discard a private argument?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

A helper receives two values and returns only the first. Its caller gives
it a public first argument and a private second argument. Can the result
go to a function that forbids private data?

In this experiment AILANG rejected the call. SEMAPRAX traced the helper's
body and cleared it. Swapping the arguments caused both tools to reject.
A [second experiment](#one-traversal-for-64-outputs) asked how much work
the SEMAPRAX checker repeats when the result contains many fields.

## What the importer knows

On December 21, 2026 the latest [release](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
was v1.2.0. Development head [d700516](https://github.com/sunholo-data/ailang/tree/d700516e5d1a1c5d26156fc66cadff4825f1daa9)
was unchanged since [Review XXIV](AILANG-TWENTY-FOURTH-REVIEW.md).
The open [timing and coverage PR](https://github.com/sunholo-data/ailang/pull/2858)
concerned a different workload. We followed up on
[multiple labels and implicit flows](https://github.com/sunholo-data/ailang/issues/2131)
and [explicit egress policy](https://github.com/sunholo-data/ailang/issues/2591)
using pure argument boundaries. No probe sends data to a real service.

- AILANG [exports parameter and return metadata](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_summary.go#L45-L68)
  and [rejects omitted security fields](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_summary_json.go#L8-L45).
  Its format distinguishes absent information from explicit empty lists.
  The SEMAPRAX policy template similarly leaves classifications unset until
  the caller supplies them. A false default could silently clear a new field.
- For our imported functions, there is no declared return label or
  declassification authority. AILANG's [import rule](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_summary.go#L345-L360)
  joins the argument labels with the intrinsic label. The actual
  `ailang iface` responses had identical types and information-flow
  summaries for five distinct bodies. Their behaviors were to return
  the first argument, return the second, return a constant, call the
  first helper, or select a result based on the first input.
- The [SEMAPRAX Project](../benchmarks/cross-language-v1/ailang/ifc/interfaces-project/semaprax.toml)
  supplies authenticated bodies across imports. Following each call
  allows the reviewer to distinguish ignored arguments, direct data and
  control over which result is chosen. This costs access to the bodies
  and excludes unavailable or unsupported callees.

## Nine paired decisions

The [AILANG driver](../benchmarks/cross-language-v1/ailang/ifc/interfaces.py)
checks one caller per case. The [paired driver](../benchmarks/cross-language-v1/ailang/ifc/interfaces_compare.py)
reviews the corresponding SEMAPRAX roots in one Project. AILANG labels
strings using an imported producer. SEMAPRAX classifies the corresponding
i64 input as `email` and permits no labels on the argument to `gate`.
The subjects share dependency patterns, with different value types and
policy mechanisms.

| Where the labelled argument goes | Cases | AILANG | SEMAPRAX |
| --- | ---: | --- | --- |
| Returned by a direct or forwarding helper | 3 | Reject | Deny as data |
| Controls a choice of two values | 1 | Reject | Deny as control |
| Ignored by a direct or forwarding helper | 3 | Reject | Clear |
| Passed to a constant-returning helper | 1 | Reject | Clear |
| Neither argument labelled | 1 | Accept | Clear |

The [nine named Project tests](../benchmarks/cross-language-v1/ailang/ifc/interfaces-project/src/tests.spx)
ran each probe at private inputs 0 and 1 while holding the public input
at 4. All four predicted dependencies changed the observed value, and
the five other outputs stayed equal. Flipping one expected value in a
private copy failed the named test. These are finite observations.
A conservative rejection can be appropriate when only an interface is
available.

The [local capture](../benchmarks/cross-language-v1/ailang/ifc/interfaces-local.json)
includes both tokenizers. These counts include the final newline.

| Nine decisions | Bytes | o200k | cl100k |
| --- | ---: | ---: | ---: |
| AILANG individual check responses | 4,686 | 1,278 | 1,262 |
| SEMAPRAX individual compact responses | 2,038 | 801 | 805 |
| SEMAPRAX compact batch | 550 | 219 | 219 |
| SEMAPRAX full batch | 35,190 | 12,892 | 12,681 |

The compact batch needs the caller's ordered policies for interpretation.
They cost 949 o200k tokens. AILANG's errors include explanations. The
SEMAPRAX full batch includes witnesses, calls and tool identities.
Comparing only response sizes excludes policy preparation, source,
interface descriptions, execution time and follow-up retrieval. These
measurements cannot establish an overall agent-cost advantage.

## One traversal for 64 outputs

The [wide driver](../benchmarks/cross-language-v1/ailang/ifc/wide.py)
generates a 16-parameter function returning a record with 64 fields.
Field number i uses input i modulo 16 as its guard and the next input
modulo 16 as its data. Every field has one dependency of each kind.
The older matrix command refuses the expanded packet at its 16 KiB
limit. Each question fits separately.

For all 1,024 pairs, the driver checked expected modes, including the
896 pairs with neither mode. It compared each of the 128 findings,
witness paths, call inventories and visits against individual reviews of
the same checked projection. The [recorded work](../benchmarks/cross-language-v1/ailang/ifc/wide-local.json)
fell from 32,896 expression visits to 514. Path work fell from 24,896 to
704. The expression counts measure reviewer work and exclude compilation,
serialization and the independent checks.

| SEMAPRAX review form | Input o200k | Output o200k |
| --- | ---: | ---: |
| 64 separate structured policies and full results | 6,592 | 50,346 |
| One label policy and full result | 516 | 13,534 |
| Same label policy and compact result | 516 | 1,494 |

The shared policy marks every source sensitive and forbids both modes
on every output. The compact result retains all 128 forbidden routes,
with full paths available by regenerating the full result.

## Reviewing the next change

Use the [label review guide](../scripts/graph_review/LINKED-LABELS.md)
to describe the checked interface and classify its leaves. A regression
test changes only an imported helper. Even though the manifest is
unchanged, replay refuses the old receipt and comparison identifies the
newly exposed argument. Another test permits a route but increases its
visit count from one to two. The optional increase check denies that
change. Policy widening is checked separately, including unused permissions.

[Reproduction instructions](../benchmarks/cross-language-v1/ailang/ifc/README.md#imported-summaries-and-wide-signatures)
cover the pinned Darwin arm64 AILANG binary, tiktoken 0.12.0 and the
SEMAPRAX adapter compiled for this study against the existing local
v0.11.0 library. The Project tests used the corresponding v0.11.0 CLI.
Both captures reproduced byte for byte. They provide no v0.12.0 build
claim. SEMAPRAX review is opt-in and limited to supported pure acyclic
functions. AILANG retains compiler-integrated labels, richer collections
and declared declassification. No result proves noninterference or
production machine-code correctness.
