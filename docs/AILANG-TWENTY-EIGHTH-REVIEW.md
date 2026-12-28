# AILANG XXVIII | What a reusable validator costs

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

On 21 December 2026 the proposed AILANG validator and SEMAPRAX agreed on
every ordered instance pointer and keyword in a five-document test.
For the same five inputs, switching from the SEMAPRAX interpreter wrapper
to a [native batch](../scripts/json_schema/BATCH.md) cut elapsed time
from 23.99 seconds to 4.28 seconds. **AILANG still finished sooner**,
including when both sides processed 640 documents in one invocation.

## What changed upstream

The [v1.2.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
lacked the [requested module](https://github.com/sunholo-data/ailang/issues/1888)
in the [previous release check](AILANG-TWENTY-SEVENTH-REVIEW.md).
[Open PR 2865](https://github.com/sunholo-data/ailang/pull/2865)
proposed eight changes. We inspected revision
[22c45ef](https://github.com/sunholo-data/ailang/tree/22c45efcdbdff4cb3ee51bead642a512d666624b).
The subsequent [fixture change](https://github.com/sunholo-data/ailang/commit/ab4428c32b30d1675a71ae43fe4d5db8a4fb30b2)
left the schema source byte-identical. Only the schema comparison below
has paired execution evidence in this study.

| AILANG proposal | SEMAPRAX behavior and practical consequence |
| --- | --- |
| [Consistent package-directory option](https://github.com/sunholo-data/ailang/issues/2612) | [Project commands](PROJECT-MANIFEST-V1.md) already take an explicit project. An explicit path also keeps validation independent of the caller's working directory. |
| [Root overrides](https://github.com/sunholo-data/ailang/blob/22c45efcdbdff4cb3ee51bead642a512d666624b/internal/pkg/overrides.go) with exact pins and a reason | The [offline resolver](OFFLINE-PACKAGE-RESOLVER-V1.md) backtracks over authenticated subjects. A root constraint cannot silently replace an exact transitive dependency. AILANG's proposed local escape hatch has different semantics. |
| [Read-only FS grant](https://github.com/sunholo-data/ailang/blob/22c45efcdbdff4cb3ee51bead642a512d666624b/internal/runner/caps_fs_mode_test.go) with monotone policy composition | The [standalone policy check](FILESYSTEM-IO-V1.md#standalone-read-only-policy-check) rejects declared write authority. [Flow review](../scripts/graph_review/FS-FLOW.md) can identify paths to writers. A static review cannot constrain a host tool at runtime. |
| [Concrete map-key warning](https://github.com/sunholo-data/ailang/blob/22c45efcdbdff4cb3ee51bead642a512d666624b/internal/pipeline/warn_map_key.go) after type checking | [Map and Set](STRING-COLLECTIONS-V2.md) reject unsupported keys. The admitted key domain is narrower, limited to string, i64 and bool. |
| [Pure compiled schema](https://github.com/sunholo-data/ailang/blob/22c45efcdbdff4cb3ee51bead642a512d666624b/std/jsonschema.ail) over decoded JSON | AILANG accepts the schema as a language value. SEMAPRAX specializes at the host boundary, then takes raw documents. Callers can reuse the resulting validators for an interactive session. |
| [Output options and separate reasoning usage](https://github.com/sunholo-data/ailang/blob/22c45efcdbdff4cb3ee51bead642a512d666624b/internal/effects/ai_step_usage.go) | [Budget policy](MODEL-BUDGET-POLICY-V1.md) intersects ceilings before dispatch and [receipts](MODEL-CALL-RECEIPT-V1.md) record provider evidence. Neither establishes that every provider reports a disjoint reasoning count. |
| [Provider routes](https://github.com/sunholo-data/ailang/blob/22c45efcdbdff4cb3ee51bead642a512d666624b/cmd/ailang/ai_routes.go) and fallible image calls | [Injected provider adapters](PROVIDER-ADAPTER-SDK-V1.md) have bounded requests and settlement checks. AILANG's proposed CLI directly names several models. No live model dispatch was exercised here. |
| [Typed embedding errors](https://github.com/sunholo-data/ailang/blob/22c45efcdbdff4cb3ee51bead642a512d666624b/std/embedding.ail) including retryability | SEMAPRAX classifies adapter outcomes separately from retry policy. This is a more general host contract. The proposed Ollama text and media helpers are more direct for that application. |

## Comparing the validators

AILANG's proposed `compile` validates the schema and retains its JSON tree.
The [implementation](https://github.com/sunholo-data/ailang/blob/22c45efcdbdff4cb3ee51bead642a512d666624b/std/jsonschema.ail#L977-L1005)
exposes `validateCompiled` for repeated checks. It reports paths, keywords
and messages, supports local JSON Pointer references and uses RE2.
Its input is already decoded. The module assumes unique keys. Its keyword
admission does not include `unevaluatedItems` or `unevaluatedProperties`.

SEMAPRAX retains the original byte offsets, rejects duplicate object keys,
and separately identifies the schema rule. Its [annotation profile](../scripts/json_schema/ANNOTATIONS.md)
tracks successful evaluations and bundled resources. The admitted regex
language and [numeric bounds](../scripts/json_schema/STRUCTURAL.md) differ.
The two implementations cover subsets of Draft 2020-12.

The [corpus](../benchmarks/cross-language-v1/ailang/schema-paired/corpus.py)
uses a local reference to a minimum of 9,007,199,254,740,993. One case
accepts the exact boundary. Subtracting one must fail at `/a~1b`.
A second violation must follow at `/name`. The other cases check a missing
required property at the root and a string in place of the integer.
Both probes also rejected an unknown keyword. The SEMAPRAX integration
tests separately exercise malformed bytes, empty input, an interleaved
second schema, stale inputs, invalid framing, and exactly 64 versus 65
failures. Those cases are outside the paired timing.

## Elapsed seconds on one Apple Silicon Mac

| Route | Five documents | 128 repetitions of five |
| --- | ---: | ---: |
| AILANG v1.2.0 evaluator with proposed module | 0.248 | 0.507 |
| Same runtime with strict bytecode | 0.234 | 0.270 |
| SEMAPRAX interpreter wrapper, one call per document | 23.992 | unmeasured |
| SEMAPRAX native CLI including setup | 4.279 | 4.859 |

[AILANG capture](../benchmarks/cross-language-v1/ailang/schema-paired/local-ailang.json)
and [SEMAPRAX capture](../benchmarks/cross-language-v1/ailang/schema-paired/local-semaprax.json)
record the binaries and observations. Each cell represents one run.
The AILANG timer covers sandbox and process startup, decoding, compilation,
validation, an extra unknown-keyword control and joined observations.
The probe copies the proposed source into scratch, changes its module
declaration, imports the decoder and adds a driver. The SEMAPRAX CLI
reads base64, prepares one native program and returns full explanations.
It checks the unknown keyword separately. The repeated CLI run also
includes the ready handshake and all 128 response frames. The older
interpreter measurement includes five host calls in one Python process.
These are practical workflow costs with different output detail.

A separate SEMAPRAX measurement spent **4.486 s** preparing the validator,
including a malformed-input execution control. The first subsequent group
of five took 12.39 ms and the median of nine groups was **5.79 ms**.
That interval covers driver launch, validation, integrity checks, packet
creation and expansion. It excludes interactive JSON transport. There is
no equivalent warm-only AILANG timer. Cold compilation remains the main
cost. Reusing the program removes repeated compilation, while the pure
diagnostic function still traverses the input once per requested ordinal.

## Transfer costs for the five documents

| Payload | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Request including schema | 630 | 354 | 333 |
| One-time preparation request | 273 | 175 | 167 |
| Ready response | 86 | 42 | 42 |
| Subsequent request by binding | 446 | 221 | 209 |
| Expanded explanations | 829 | 204 | 217 |
| Bound mixed packet | 185 | 79 | 80 |
| Compact table for offline expansion | 690 | 305 | 310 |

For this schema the request handshake pays for itself at the second
request in both tokenizations. A receiver that needs the compact table
breaks even on response tokens at the third group. These savings compare
SEMAPRAX formats. AILANG's joined test observations carry less information.

## Reproduction and limits

Follow the [paired instructions](../benchmarks/cross-language-v1/ailang/schema-paired/README.md)
and [native tool setup](../scripts/json_schema/BATCH.md). Use the pinned
AILANG source and binary with the default evaluator and strict bytecode,
each at one and 128 repetitions. With the three SEMAPRAX tool paths
exported, the focused regressions run from `scripts/json_schema`.

```sh
python3 -B -m unittest test_native_wire test_validate_batch test_diagnostic_batch
python3 -B -m unittest test_native_session
```

The local SEMAPRAX 0.11.0 CLI reports an unknown commit. The emitter used
the prebuilt private library. This study establishes neither a fresh
compiler build nor general production machine-code correctness. No full
quality gate ran. The driver uses a private native ABI and accepts at most
4,096 bytes per document. AILANG's proposed API is more flexible for
ad hoc schema values. A prepared SEMAPRAX session is most useful when
the application knows its schemas before it receives documents.

OPT #2580–#2585 cover native execution, framing and the mixed command.
#2586–#2589 cover the probes, parity tests, costs and upstream review.
#2590–#2594 cover session reuse, repeated measurement, readiness and
failure limits.
