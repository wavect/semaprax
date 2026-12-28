# AILANG XXVII | Which values should an agent repair?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

An API response contains two invalid quantities. Both violate the same
schema rule. A single schema pointer tells an agent what rule matters,
but leaves it looking for the values to change. The new
[diagnostic command](../scripts/json_schema/DIAGNOSTICS.md) returns both
locations and keeps their byte offsets in the original document.

## Upstream comparison

We rechecked [AILANG v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
and [development head 79e3dde](https://github.com/sunholo-data/ailang/tree/79e3dde693534bacb7267818c7ca3c9d820099e2)
on December 21, 2026. The [two commits since the last study](https://github.com/sunholo-data/ailang/compare/d700516e5d1a1c5d26156fc66cadff4825f1daa9...79e3dde693534bacb7267818c7ca3c9d820099e2)
include [the merged Windows timing and coverage triage](https://github.com/sunholo-data/ailang/pull/2858).
There were no open PRs at the check. The [standard library](https://github.com/sunholo-data/ailang/tree/79e3dde693534bacb7267818c7ca3c9d820099e2/std)
still includes `json.ail` without `jsonschema.ail`. The [release probe](../benchmarks/cross-language-v1/ailang/schema-import/README.md)
again accepted the working `std/json` control and reported the proposed
`std/jsonschema` module missing. The capture reproduced byte for byte.

[Issue 1888](https://github.com/sunholo-data/ailang/issues/1888) asks
for a pure operation that takes a schema and a document and returns a
list of failures. The reporter had already written a validator in AILANG.
What matters for this comparison is the specific standard-library API
and the cost of obtaining actionable output. AILANG also has an
[API schema converter](https://github.com/sunholo-data/ailang/blob/79e3dde693534bacb7267818c7ca3c9d820099e2/internal/apiserver/schema/schema.go)
for deriving descriptions from type signatures. That is a separate task
from checking a supplied response against a schema.

| Question | AILANG proposal | SEMAPRAX v5 |
| --- | --- | --- |
| When is the schema supplied? | As a runtime JSON value | As a file to the host command, specialized before execution |
| What does the program return? | A list of validation errors | Pure indexed results, up to 64 displayed failures plus an overflow probe |
| What can a caller locate? | Requested instance pointer, keyword and message | Those fields, an independent schema pointer and a UTF-8 byte offset |
| What happens to unsupported keywords? | Strict rejection requested | Admission refuses the schema with a pointer before validation |
| What vocabulary is supported? | Draft 2020-12 and local references requested | The [v4 subset](../scripts/json_schema/ANNOTATIONS.md) with a [bounded pattern language](../scripts/json_schema/PATTERNS.md) |

These observations support a comparison with a documented need. There is
no AILANG validator latency or token baseline in this study.

## When a second failure changes the answer

For a string schema with a constant of 2 and a rule forbidding numbers,
the input `1` fails three independent assertions. The first implementation
returned immediately on a type mismatch. The current generator permits
later queries to report `const` and `not` as well. A string length rule
remains inapplicable to a number.

There is a different hazard in a successful alternative. Advancing a
counter inside a failed predicate could make that predicate appear to
succeed on the next query. [Generated rule calls](../scripts/json_schema/diagnostic_flow.py)
therefore separate a yes-or-no check from a visit that can contribute
failures. Only the latter consumes an ordinal. The same separation keeps
a failed `contains` match from creating an error for each nonmatching item.

For a concrete example take the following input, including its initial
space. The schema requires a string at the first array position and
integers in subsequent positions.

```json
 {"é/~": [0, false]}
```

| Byte | Instance pointer | Schema pointer |
| ---: | --- | --- |
| 11 | `/é~1~0/0` | `/properties/é~1~0/prefixItems/0/type` |
| 14 | `/é~1~0/1` | `/properties/é~1~0/items/type` |

The [renderer](../scripts/json_schema/instance_paths.py) counts raw bytes,
decodes the member name and applies [RFC 6901 escaping](https://www.rfc-editor.org/rfc/rfc6901#section-4).
The two-byte character and the initial space both affect offsets. Changing
the whitespace invalidates a compact response even if its JSON meaning
stays the same. Paths disclose keys. They do not echo the failed values.

## What ran

- The [independent corpus](../benchmarks/cross-language-v1/ailang/schema-suite/ANNOTATIONS.md#v5-first-result-compatibility)
  checked 75 schema groups and 205 documents. All v5 first codes matched
  the [earlier v4 results](AILANG-TWENTY-SIXTH-REVIEW.md), including the
  93 documents expected to fail. The runner rejects missing or partial
  results and treats a document or resource error as a failed comparison.
- A [separate capture](../scripts/json_schema/local-diagnostics.json)
  covers 38 documents across 18 schemas. Twelve passed, 26 failed and
  13 produced multiple failures. The interpreter, native C and Core Wasm
  agreed with the 41 independently specified failure words and all
  end markers. The largest group used 112,854 interpreter steps with
  the default one-million-step budget. The driver also checked formatting,
  persistent identifiers, effect-free declarations and strict-reader calls.
- The [live command](../scripts/json_schema/validate_document.py) checks
  the generated module and helpers in a private project. It sends only a
  result code through compiler stdout. The host can render messages or
  return compact data for a caller with matching inputs. The command
  performs another interpreter execution for each requested ordinal.
  Use the generated API directly for repeated queries.

## When a compact result is worth sending

The [cost replay](../scripts/json_schema/diagnostic_costs.py) reconstructs
every explanation from the [checked words](../scripts/json_schema/local-diagnostics.json).
Its [totals](../scripts/json_schema/local-diagnostic-costs.json) sum 18
independently encoded groups, except for the final mixed response, which
is sent once. Tiktoken 0.12.0 counted the exact serialized JSON bytes.

| Transfer | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Setup for 18 compact tables | 10,136 | 5,098 | 5,151 |
| First result only, sparse rule rows | 2,265 | 1,076 | 1,097 |
| Full explanations for all 38 documents | 6,437 | 1,541 | 1,626 |
| Indexed words alone, including end markers | 426 | 215 | 215 |
| 38 separately bound packets | 7,014 | 3,586 | 3,608 |
| 18 packets grouped by schema | 3,834 | 1,895 | 1,902 |
| One mixed-schema packet | **734** | **298** | **298** |

Two digests per document cost more than the short explanations.
Grouping by schema saved bytes but still used more tokens than expanded
JSON. The [mixed response](../scripts/json_schema/diagnostic_batch.py)
instead binds the ordered request once, including every schema binding,
document length and document byte. The receiving tool needs those exact
requests and previously verified tables. It reproduced every expanded
JSON line byte for byte.

With tables already shared, the mixed response used **80.7% fewer
cl100k tokens and 81.7% fewer o200k tokens** than full explanations.
Sending all 18 tables with the first response costs 5,396 and 5,449
tokens respectively. For repeated batches with these same costs the
mixed route breaks even on the fifth cl100k batch and fourth o200k batch.
For one-off human review, sending explanations directly is cheaper.
The raw indexed words omit request binding. The first-result sparse
format omits subsequent failures and byte locations. Neither is equivalent
to the mixed packet. Figures exclude the input documents, generation,
compiler time and any transport framing outside these JSON messages.

## Reproduction and limits

Use the [local replay environment](../scripts/json_schema/EXTENDED.md#reproduce-the-measurements)
with a private scratch directory, the matching CLI and library, and
tiktoken 0.12.0 with both tokenizers cached. Run one command at a time
from the repository root.

```sh
D=scripts/json_schema
B=benchmarks/cross-language-v1/ailang/schema-suite
"$PYTHON" -I -B "$D/verify_diagnostics.py" --scratch "$TMPDIR" --verify "$D/local-diagnostics.json"
"$PYTHON" -I -B "$D/diagnostic_costs.py" --verify "$D/local-diagnostic-costs.json"
"$PYTHON" -I -B "$B/first_codes.py" --compiler "$SPX" --scratch "$TMPDIR" --verify "$B/local-first-codes.json"
```

Add `--group independent` to the first command for the multi-keyword
regression. `--group nested` selects the Unicode example. See the
[direct command](../scripts/json_schema/DIAGNOSTICS.md#check-a-document)
for an individual schema and document.

The runs used the local prebuilt SEMAPRAX 0.11.0 CLI and library from
[the preceding study](AILANG-TWENTY-SIXTH-REVIEW.md#exact-diagnostics-and-transfer-costs).
The CLI reports an unknown commit. This experiment checked generated
validators with those tools. It does not establish a current-head compiler
build, production code-generation correctness or full Draft 2020-12
conformance. Repeated indexed traversal can repeat work. A long result
list may require multiple invocations and the display stops after 64
failures. A caller must treat a truncation flag as an incomplete list.
The host renderer checks the packet shape, exact inputs and matching
tables. Only execution can establish what a validator actually returned.

## Implementation record

- [Indexed profile](https://github.com/wavect/semaprax/issues/2566),
  [container traversal](https://github.com/wavect/semaprax/issues/2567),
  [predicate isolation](https://github.com/wavect/semaprax/issues/2568)
  and [independent failures](https://github.com/wavect/semaprax/issues/2577).
- [Instance pointers](https://github.com/wavect/semaprax/issues/2569),
  [bound packets](https://github.com/wavect/semaprax/issues/2570),
  [offline explanations](https://github.com/wavect/semaprax/issues/2571)
  and [live validation](https://github.com/wavect/semaprax/issues/2575).
- [Three engines](https://github.com/wavect/semaprax/issues/2572),
  [compatibility](https://github.com/wavect/semaprax/issues/2573),
  [transfer costs](https://github.com/wavect/semaprax/issues/2574),
  [one-schema batches](https://github.com/wavect/semaprax/issues/2576)
  and [mixed schemas](https://github.com/wavect/semaprax/issues/2578).
