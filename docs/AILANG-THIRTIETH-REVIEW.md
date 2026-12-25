# AILANG XXX | Coverage of runtime JSON schemas

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

The reusable SEMAPRAX validator now executes **354 of 354 selected decisions**
from the pinned JSON Schema Test Suite. All match the expected verdicts.
The [previous engine](AILANG-TWENTY-NINTH-REVIEW.md) executed 147 and refused
207. The [new replay](../benchmarks/cross-language-v1/ailang/schema-paired/replay_runtime.py)
fails on any refusal, malformed document result, exhausted limit, mismatch
or change to the expected totals.

## What we learned from AILANG

On 21 December 2026 the [v1.3.0 preparation PR](https://github.com/sunholo-data/ailang/pull/2866)
merged while we were working. The latest published CLI we found was
[v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0).
We fetched [the module at the preparation merge](https://github.com/sunholo-data/ailang/blob/5fade6d04ff42a0e2058635d2369507913cd11bf/std/jsonschema.ail)
and checked that its SHA-256 was identical to the module from
[PR 2865](https://github.com/sunholo-data/ailang/pull/2865).
The [earlier review](AILANG-TWENTY-EIGHTH-REVIEW.md) covers the related
package, filesystem, key type, provider and embedding changes.

AILANG's pure API takes decoded JSON values. A caller can retain a checked
schema and invoke validation from ordinary language code. Its validator
checks regular expressions when admitting a schema. During traversal it
calls the regex compiler again on patterns for names and values. The code
alone cannot establish how much work the underlying engine caches.
SEMAPRAX now builds the transition tables once per distinct expression in a
plan. Both approaches avoid native code generation on schema changes.

| Design choice | Consequence for callers |
| --- | --- |
| AILANG uses Go RE2 | It accepts a wider regex language. SEMAPRAX supports a [bounded subset](../scripts/json_schema/EXTENDED.md#execution-order-and-limits) with a pinned Unicode Letter classification. |
| AILANG groups named property checks and pattern checks | SEMAPRAX walks document members in input order. For each member it applies the named rule and every matching pattern, then uses the fallback only if none matched. Diagnostic order can differ outside the paired cases. |
| AILANG accepts local JSON pointers | SEMAPRAX additionally resolves [bounded bundled resources](../scripts/json_schema/ANNOTATIONS.md) including admitted dynamic overrides, without fetching a URI. |
| AILANG enumerates accepted keywords | The inspected module lacks unevaluated item and property handling. Those keywords account for the previous 207 refusals by fixture family. We did not run AILANG on these 354 decisions. |
| SEMAPRAX retains raw documents | A compact failure can identify a precise byte offset, including an escaped key. Offline expansion can reuse the requesting client's exact bytes. |

Two open upstream reports also shaped the verification. The
[bytecode contracts issue](https://github.com/sunholo-data/ailang/issues/2616)
describes the cost of choosing a faster mode with different checks.
We kept runtime admission, document validation and expansion in the timed
path and compared complete reports with specialization separately.
The [verification status report](https://github.com/sunholo-data/ailang/issues/2688)
illustrates why a run with no refutations still needs separate counts of
unsupported and failed executions. We preserve those counts even at zero.
Neither experiment measures contract proving. The
[egress policy request](https://github.com/sunholo-data/ailang/issues/2591)
remains a separate question about program effects. The [earlier label
analysis](AILANG-TWENTY-FOURTH-REVIEW.md) documents SEMAPRAX's scope there.

## Why the previously refused cases pass

A schema can cover an element through a successful alternative even if its
sibling never mentions that element. For example, with `contains` checking
strings and `unevaluatedItems` checking booleans, `["x",true]` succeeds.
The string is covered by the match and only the boolean reaches the fallback.
A failed alternative must leave no such coverage.

[The lowerer](../scripts/json_schema/runtime_plan.py) gives references and
conjunction children separate scopes. The [validator](../scripts/json_schema/runtime.spx)
replays successful branches for the current member or index. This avoids
mutable shared sets and can repeat predicate work on large documents.
An explicit true fallback marks locations as covered for a parent.
The admitted recursive reference returns to the root rule only after
descending to a child. General cycles still fail admission.

| [Pinned results](../benchmarks/cross-language-v1/ailang/schema-paired/coverage-replay.json) | Previous matches | Current matches |
| --- | ---: | ---: |
| Unevaluated properties | 0 | 134 |
| Unevaluated items | 0 | 71 |
| Negation, including two nested property cases | 38 | 40 |
| Other selected families | 109 | 109 |
| Total | 147 | 354 |

This sample comes from two earlier studies at
[revision b529d5f](https://github.com/json-schema-org/JSON-Schema-Test-Suite/tree/b529d5fbf5e200f4723c3a7f895ca1e8aeb07572/tests/draft2020-12).
Its mix favors annotation cases. It does not establish full Draft 2020-12
conformance. See [the vocabulary semantics](https://json-schema.org/draft/2020-12/json-schema-core.html#section-11).

## Local measurements

[Three fresh processes per cell](../benchmarks/cross-language-v1/ailang/schema-paired/coverage-comparison.json)
ran serially on one Apple silicon Mac under the same sandbox profile.
Medians include launch, schema processing, validation and output in
milliseconds. The AILANG driver adds a decoder import and a test entry point
to a renamed copy of the merged module. It prints paths and keywords and
checks unknown-keyword refusal. SEMAPRAX consumes stdin, checks the pin,
performs an empty-input control and emits expanded reports. The separate
suite checks unknown-keyword refusal. Each timed run checked expected
decisions and ordered paths and keywords.

| Workload | AILANG default | AILANG strict bytecode | Installed SEMAPRAX |
| --- | ---: | ---: | ---: |
| Five documents | 236.1 | 235.9 | 71.0 |
| Prepared session, 128 batches of five | 508.4 | 270.9 | 213.7 |
| Six schemas and 21 documents | 241.8 | 241.3 | 76.7 |
| Three schemas and 15 [pattern cases](../benchmarks/cross-language-v1/ailang/schema-paired/pattern_probe.py) | 237.5 | 237.2 | 77.2 |

The [one-time build](../benchmarks/cross-language-v1/ailang/schema-paired/coverage-build.json)
took 8.71 s with an existing emitter, Apple Clang 21 and a prebuilt SEMAPRAX
0.11.0 CLI reporting an unknown commit. This cost exceeds every individual
workload. The measurement describes installed workflows on this host.
Different output formats, process boundaries and startup costs prevent
isolating evaluator speed. No full gate ran.

### Compact responses

[Offline replay](../scripts/json_schema/RUNTIME.md#replay-a-packet-without-the-engine)
rebuilds the binding from the request and a trusted engine pin. It checks
packet structure and correspondence without launching the engine. A client
that already has the source helpers and retains its exact inputs can avoid
receiving tables. Pin provisioning and helper installation are outside these
[transfer measurements](../benchmarks/cross-language-v1/ailang/schema-paired/coverage-runtime.json).
Each column counts `o200k_base` tokens.

| Batch | Original request | Expanded reply | Compact reply | Separate tables if sent |
| --- | ---: | ---: | ---: | ---: |
| Five documents | 333 | 217 | 81 | 456 |
| Six schemas | 832 | 672 | 175 | 2,595 |
| Pattern cases | 399 | 431 | 132 | 1,258 |

The compact replies saved 63–74% of response tokens with retained inputs.
Counting each request as well gives savings of 25–36%. These figures
compare SEMAPRAX encodings. Offline replay reproduced all three full outputs
byte for byte. It does not establish that the producer actually ran validation.

### Verification and issue scope

The focused checks included 48 tests and two additional native comparisons
covering 21 annotation and pattern documents and 15 predicate and decimal
documents. A separate 30-document run compared expanded bytes with
specialization. The earlier engine failed the new source identity check even
with its own correct digest. Eight hand-checked fixtures ran on the
interpreter, native C and Core Wasm. They cover selected paths, including
the order of two pattern failures. They cannot establish general backend
correctness.

Issues #2615–#2619 cover lowering and traversal. #2620–#2625 cover the
strict replay, specialization comparison, recursive descent, paired timings,
cross-backend checks and migration. #2626 adds offline packet expansion.
[Reproduce the measurements](../benchmarks/cross-language-v1/ailang/schema-paired/README.md#installed-engine-comparison).
