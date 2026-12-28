# AILANG XXIII | Field selection, updates and guarded variants

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

A private identifier and a public count can travel together. Should the
count still be publishable after the record passes through a helper?
Should an observer be able to learn one bit from which case a program
chooses? We paired sixteen static checks, then ran a separate experiment
to see which predicted return dependencies actually changed a value.

## What AILANG keeps and where precision changes

On December 21, 2026 the latest [release](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
was v1.2.0. We ran its Darwin arm64 executable at
[4d26ca1](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d)
and inspected [development head d700516](https://github.com/sunholo-data/ailang/tree/d700516e5d1a1c5d26156fc66cadff4825f1daa9).
The sole open [pull request](https://github.com/sunholo-data/ailang/pull/2858)
concerned timing and coverage triage. The open issues most relevant here
were [conditional flows](https://github.com/sunholo-data/ailang/issues/2131),
[opt-in egress](https://github.com/sunholo-data/ailang/issues/2591) and
[label-aware tracing](https://github.com/sunholo-data/ailang/issues/1132).

- **At the call boundary**, [issue #2196](https://github.com/sunholo-data/ailang/issues/2196)
  motivated positional checks. AILANG carries a
  [shape alongside the whole-value label](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_param_bound_struct.go#L9-L35).
  Matching a parameter's demands against that shape prevents a label on
  one sibling from satisfying a different field's requirement. The
  [upstream cases](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_param_bound_2196_test.go#L62-L98)
  include swapped positions, wrappers, lists and updates. Both tools
  distinguished matched and swapped sink positions here.
- **At a projection**, it matters where the label came from. AILANG's
  [declared-field tests](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_declared_test.go#L85-L106)
  keep an unlabelled sibling clean. We reproduced that behavior on a
  typed parameter. In a locally constructed record, a labeled expression
  also contributes to the record's flow label. The
  [projection rule](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_check.go#L301-L320)
  can carry that label to a public sibling. An alias or helper can expose
  the same distinction.
- **At an update**, [the checker](https://github.com/sunholo-data/ailang/blob/d700516e5d1a1c5d26156fc66cadff4825f1daa9/internal/types/ifc_param_bound_struct.go#L437-L474)
  replaces the field in its shape while retaining the base's joined label.
  A projection of a freshly overwritten constant can still be rejected.
  The SEMAPRAX reviewer keeps dependencies per field. Replacing a value
  removes its old dependencies from that field, while calls evaluated
  during construction still count at their own boundaries.
- **At a match**, [AILANG's rule](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/types/ifc_check.go#L281-L299)
  gives pattern variables the scrutinee's combined label. A choice between
  alternatives can also reveal information through control flow. Our
  reviewer tracks possible cases, tag choice and payload fields separately.
  Guard fallthrough contributes to later alternatives for the same case.
  An unrelated case stays independent of that guard.

## Paired release observations

Each [AILANG program](../benchmarks/cross-language-v1/ailang/ifc/structured.py)
ran under the existing sandboxed release checker in a new directory.
The [SEMAPRAX fixture](../benchmarks/cross-language-v1/ailang/ifc/structured.spx)
uses the same dependency questions with integers, external source labels
and explicit argument policies. AILANG uses string refinements, an email
label and a negative sink constraint. The tools check different language
constructs and policy contracts. The paired probes are static.

| Value at the selected boundary | Cases | AILANG v1.2.0 | SEMAPRAX v2 review |
|---|---:|---|---|
| Private field, declared or constructed, directly or forwarded | 3 | Rejected | Denied, data |
| Public sibling on a declared parameter | 1 | Accepted | Clear |
| Public sibling on a constructed or forwarded record | 2 | Rejected | Clear |
| Field overwritten by a public constant | 1 | Rejected | Clear |
| Private value copied to the public field | 1 | Rejected | Denied, data |
| Sensitive field outside the constrained sink position | 1 | Accepted | Clear |
| Sensitive field in the constrained position | 1 | Rejected | Denied, data |
| Private payload extracted from a variant | 1 | Rejected | Denied, data |
| Public payload next to a private payload | 1 | Rejected | Clear |
| Sensitive case choice or payload-controlled choice of constants | 2 | Accepted | Denied, control |
| Corresponding public choices | 2 | Accepted | Clear |

Ten decisions agreed. Four differences concern sibling or overwrite
precision. Two concern implicit flows under our chosen policy. A policy
that intentionally tracks only explicit copies can reasonably differ.
Every paired SEMAPRAX question requires a visit to its named sink. The
driver additionally checks the exact visit count, including both possible
calls in each tag-choice example. A missing target cannot silently score
as a clean observation.

## What actually changed at runtime

The [interpreter experiment](../benchmarks/cross-language-v1/ailang/ifc/structured_interpreter.py)
builds a closed caller over the pinned pure fixture and changes one scalar
argument from 0 to 1. It checks each caller's projection and independently
runs it with the supplied SEMAPRAX interpreter. Its policy selects the
return. The static comparison above instead selects an argument boundary.

| Static prediction | Observed return changed | Observed return stayed equal |
|---|---:|---:|
| Data | 4 | 0 |
| Control | 3 | 1 |
| No dependency | 0 | 7 |

The [thirty observations](../benchmarks/cross-language-v1/ailang/ifc/structured-observations.json)
include a guard whose left payload switches the return from 7 to 1.
Varying only its right sibling leaves the return at 1. The equal-arm
control returns 7 in both runs and still triggers a conservative control
finding. These are finite observations at two inputs. They give no proof
for other inputs or backends.

## Cost of a decision

[Local measurements](../benchmarks/cross-language-v1/ailang/ifc/structured-local.json)
count complete UTF-8 stdout responses, including the final LF, with
tiktoken 0.12.0 and `o200k_base`. The two drivers reproduced their
respective output bytes on repeat runs with the same tools.

| Output for 16 questions | Responses | Bytes | Tokens |
|---|---:|---:|---:|
| AILANG checker JSON | 16 | 4,971 | 1,500 |
| SEMAPRAX full receipts | 16 | 28,052 | 11,360 |
| SEMAPRAX individual briefs | 16 | 2,694 | 1,093 |
| SEMAPRAX full packet | 1 | 12,290 | 3,769 |
| SEMAPRAX packet brief | 1 | 541 | 235 |

One packet cut summary tokens by 78.5% versus sixteen individual SEMAPRAX
briefs. The packet shares a subject and a receipt digest. Its ordered rows
retain every verdict, visit count and affected source/mode count.
AILANG accepted responses took only 30 tokens each and its errors include
guidance. A SEMAPRAX brief needs the original questions for interpretation
and the full receipt for paths. Output sizes exclude inputs, tool calls,
retrieval and runtime. They cannot establish an overall model-cost or
speed advantage.

## Reproduce and interpret

Use the [driver instructions](../benchmarks/cross-language-v1/ailang/ifc/README.md#field-selection-and-variant-cases)
and [policy examples](../scripts/graph_review/STRUCTURED-REVIEW.md).
The [previous scalar review](AILANG-TWENTY-SECOND-REVIEW.md) continues to
use v1. Earlier receipts preserve their original tool hashes.

AILANG has broader compiler-integrated coverage, including structured
demands over lists and function-valued fields. SEMAPRAX v2 is an opt-in
local analysis of flat, explicitly identified Copy data in pure acyclic
functions. It does not enforce a language-wide label policy, cover owned
or recursive data, prove noninterference or verify generated machine code.
