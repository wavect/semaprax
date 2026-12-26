# AILANG XXVI | Which parts of this JSON document have already passed?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

An upstream [AILANG report](https://github.com/sunholo-data/ailang/issues/1888)
describes an example that disagreed with its schema. Checking the example
against business rules alone missed the discrepancy. A validator must also
know which fields and positions a successful alternative checked. Otherwise
a closed response can admit a field seen only in a failed branch.

The [new SEMAPRAX profile](../scripts/json_schema/ANNOTATIONS.md) agreed
with **205 of 205** expected results in the two upstream keyword files.
The previous structural profile admitted schemas covering 50 of these
documents. This change adds 155 checks without changing the existing
profiles' acceptance contracts.

## What AILANG already does

We inspected the [v1.2.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
and rechecked [development head](https://github.com/sunholo-data/ailang/tree/d700516e5d1a1c5d26156fc66cadff4825f1daa9)
on December 21, 2026. The open [timing work](https://github.com/sunholo-data/ailang/pull/2858)
concerns another workload. Three separate interfaces matter for this comparison.

- The [JSON library](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/json.ail)
  exposes JSON values to programs and distinguishes exact signed integers
  from other numbers. This lets a program implement its own domain rules.
- AILANG's [API schema converter](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/apiserver/schema/schema.go)
  turns type signatures into schemas for API consumers.
  The [internal registry](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/schema/registry.go#L137-L149)
  checks a protocol identifier when present. Neither interface establishes
  that an arbitrary response validates against a user-supplied schema.
- The [sandboxed release probe](../benchmarks/cross-language-v1/ailang/schema-import/README.md)
  type-checked a `std/json` control. Loading `std/jsonschema` produced
  the specific missing-module diagnostic. This identifies the state of
  that proposed import in one distribution. AILANG applications can still
  supply a validator themselves, as the upstream reporter did.

The proposed AILANG API would accept a schema at runtime and return a list
of failures with instance paths. SEMAPRAX specializes one fixed schema
before deployment and returns a first-failure code with a schema pointer.
Both distinctions matter when choosing an integration. There is no paired
execution time or token comparison with an AILANG validator here.

## How a failed branch can leak a field

Take a schema with one branch for a string `ref` and another for a Boolean
`choice`. Allow an extra field only when its value is an integer.

| Document | Expected decision | Reason |
| --- | --- | --- |
| `{"ref":"ok","choice":true}` | Accept | Both alternatives succeed and contribute keys. |
| `{"ref":"ok","choice":"failed"}` | Reject | Only the first succeeds. The unclaimed string fails the integer fallback. |
| `{"choice":true,"extra":4}` | Accept | The fallback checks the unclaimed integer. |

The same distinction applies to arrays. A successful `contains` condition
can claim several disjoint positions. A failing alternative cannot claim
even the elements that passed one of its inner rules.
[Section 11 of the core specification](https://json-schema.org/draft/2020-12/json-schema-core#section-11)
defines which successful evaluations contribute.

[The planner](../scripts/json_schema/annotations_v4.py) follows references
and applicators at one instance location. It reuses top-level alternative
results, reevaluates selected nested predicates and tests dependency keys
by decoded name. This avoids an allocated per-document annotation tree
at the cost of extra scans. The expansion budget includes repeated calls.
Coverage never crosses a member or array-element boundary.

## What the independent cases exposed

The [pinned suite](../benchmarks/cross-language-v1/ailang/schema-suite/ANNOTATIONS.md)
contains 75 Draft 2020-12 groups. All 112 valid and 93 invalid documents
received the expected interpreter verdict. A malformed document or resource
limit cannot count as a schema rejection.

| Keyword | Documents admitted by v3 | Documents executed by v4 | Matches |
| --- | ---: | ---: | ---: |
| `unevaluatedItems` | 0 | 71 | 71 |
| `unevaluatedProperties` | 50 | 134 | 134 |

Three groups initially remained outside the new profile. Two rely on
bundled identifiers and dynamic anchors. The resolver checks the local
anchor before applying a root override, as required by the
[dynamic reference rule](https://json-schema.org/draft/2020-12/json-schema-core#section-8.2.3.2).
All resources must be present in the input. The third uses a property
that refers back to the root. The compiler rejected the first recursive
implementation because the cycle reached inline array storage. Specializing
the root at each permitted document depth removed the cycle and kept the
original pointer for failures at any depth. This increases generated code
size and applies only to the [documented recursion shape](../scripts/json_schema/ANNOTATIONS.md#references-and-authority).

## Exact diagnostics and transfer costs

The [seven local groups](../scripts/json_schema/verify_annotations.py)
check 39 separately authored documents in the interpreter, native C and
Core Wasm. All three returned the expected codes. The driver also checks
canonical formatting, persistent effect-free declarations in the project
query, the strict reader and decimal-domain calls, and lossless diagnostic
reconstruction. The largest group used 204,850 of the default 1,000,000
interpreter steps. The specialized recursive validator occupied 32,523
source bytes. The other six validators ranged from 3,583 to 7,852 bytes.

The following totals sum the [captured measurements](../scripts/json_schema/local-annotations.json)
for seven independent schemas. Token counts use tiktoken 0.12.0. Each
batch has its own vocabulary of error codes.

| Transfer | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Seven full generation reports | 5,637 | 2,424 | 2,499 |
| Seven compact setup tables | 4,596 | 2,213 | 2,233 |
| Expanded results | 1,755 | 534 | 553 |
| Sparse packets with observed rules | 1,089 | 502 | 505 |
| Codes with already shared tables | 83 | 78 | 78 |

On these short batches the sparse packets save 32 and 48 tokens respectively.
Sending tables and codes once costs more than sending the expanded results.
With identical batch sizes and distributions, five repetitions across all
seven schemas amortize the compact setup in both tokenizers. The codes
require the correct table and a separately trusted binding. These figures
exclude source generation, schema transmission and compiler time.

The [replay commands](../scripts/json_schema/ANNOTATIONS.md#replay) use
a local prebuilt SEMAPRAX 0.11.0 CLI and library on Darwin arm64. The CLI
reported an unknown commit. The SHA-256 digests are
`a04e1b1d1206c052e997bbaaa8f8bbf4b6b5f738a962faabac8c139529a42a4a` (CLI)
and `7f3194af546aa593ad8917dd845bc660d5b7e344b4cf949a4fdce6601785705d` (library).
No current-head compiler build, general machine-code proof, hosted run or
full JSON Schema conformance claim follows from these checks.

## Implementation record

- [Profile](https://github.com/wavect/semaprax/issues/2555),
  [nested branches](https://github.com/wavect/semaprax/issues/2556)
  and [conditional coverage](https://github.com/wavect/semaprax/issues/2557).
- [Objects](https://github.com/wavect/semaprax/issues/2558),
  [arrays](https://github.com/wavect/semaprax/issues/2559)
  and [compact tables](https://github.com/wavect/semaprax/issues/2560).
- [Release probe](https://github.com/wavect/semaprax/issues/2561),
  [three-engine replay](https://github.com/wavect/semaprax/issues/2562)
  and [reference suite](https://github.com/wavect/semaprax/issues/2563).
- [Bundled anchors](https://github.com/wavect/semaprax/issues/2564)
  and [guarded recursion](https://github.com/wavect/semaprax/issues/2565).
