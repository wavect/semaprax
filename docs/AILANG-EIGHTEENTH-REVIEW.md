# AILANG XVIII | Exact JSON values, pointers and checked schemas

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: agent integrators, language designers and benchmark maintainers.

An ID written as `9007199254740993` survived AILANG's JSON lookup. The
same ID written as `9007199254740993.0` came back one lower. The SEMAPRAX
reader returned the same exact ID for both inputs. This matters when an
agent reformats a tool response and a second program uses the ID to select
a record.

[Released observations](../benchmarks/cross-language-v1/ailang/json/README.md) · [Exact conversion](../examples/json-integer/README.md) · [Pointer lookup](../examples/json-pointer/README.md) · [Compile a validator](../scripts/json_schema/README.md)

## Which behavior shipped?

This study uses Sunholo's [v1.2.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
for macOS arm64, matched to [the tag's source](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d).
The [JSON Schema proposal](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/design_docs/planned/v1_2_0/m-std-jsonschema.md)
describes pure validation, local references, error paths and execution
across runtimes. The release checker accepted a working `std/json`
program and rejected an import of `std/jsonschema` as a missing standard
module. Schema validation below is a SEMAPRAX experiment. There is no
released AILANG schema execution time to compare.

AILANG's [JSON type](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/json.ail#L14-L24) distinguishes signed
integers from floating numbers. The [decoder](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/eval/json_decode_core.go#L33-L48)
tries integer conversion for integer spellings. Decimal and exponent
forms reach the floating representation. [getInt](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/json.ail#L220-L237)
checks whether the stored value is integral and in range. By then the
original decimal digits can already be lost.

All 44 probe modules produced the same output in ordinary, bytecode and
strict bytecode modes. Each returned 38 success values and six errors.
All 132 processes exited successfully. The [evaluator](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/json_decode.go#L119-L122)
and [VM](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/vm/builtins_json.go#L193-L210) share the decoder,
so agreement is useful execution evidence but cannot independently
establish numeric accuracy. We also checked actual values against decimal
and rational arithmetic. The [raw receipt](../benchmarks/cross-language-v1/ailang/json/local.json)
retains the input, decoded tree and lookup outcome.

## Matched numeric documents

The contract here asks for the mathematical integer when it fits signed
64 bits, or absence otherwise. A correct refusal counts as a match. A
failure to decode the enclosing document is tracked separately. This
criterion is stricter than checking integrality after binary64 conversion.

| Route, per mode | Exact matches | Different answers | Decode failures |
| --- | ---: | ---: | ---: |
| AILANG ordinary, bytecode, strict bytecode | 16 | 8 | 1 |
| SEMAPRAX interpreter, native C, private Core Wasm | 25 | 0 | 0 |

The [matched verifier](../examples/json-integer/tests/verify.py) pins the
AILANG receipt and consumes the original 25 object documents. It also
checks 88 independent cases on each route. AILANG rounded
`1.0000000000000001` to an integer, accepted `-9223372036854775809`
as the minimum i64 and lost the in-range `9223372036854775807.0`.
It rejected `1e400` during decoding. SEMAPRAX preserved that valid JSON
number and refused its conversion to i64.

[The reader](../examples/json-integer/src/exact.spx) works on the exact
decimal span. It cancels trailing zeros against the decimal shift, caps
exponent work by input length and accumulates negative digits so that
the minimum signed value remains representable. It uses no floating
conversion and allocates no decimal big integer. Its span entry assumes
the enclosing document and value position have already been checked.

## Decide ambiguity before applying a schema

AILANG retained duplicate members in order and [selected the first](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/json.ail#L78-L96),
including when the same name was spelled with a Unicode escape. An unpaired
surrogate became U+FFFD. In the new SEMAPRAX paths, those documents fail
before selection, even when the ambiguous key is outside the requested
branch. The preexisting [strict scanner](STRICT-JSON-SCAN-V1.md) still
offers both policies to callers. Rejecting ambiguity is a deliberate
choice for agent inputs.

[JSON Pointer](../examples/json-pointer/README.md) exposes the exact byte
range of a selected value without building an owned tree. It implements
the string form of [RFC 6901](https://www.rfc-editor.org/rfc/rfc6901).
For example, `/a~1b/0` selects element zero beneath the key `a/b`.
An empty pointer selects the root. A member named `01` is legal in an
object, while the same array index is refused. Sixty-four cases passed
on each of the three local SEMAPRAX routes.

## Compile once and retain the error map

The [generator](../scripts/json_schema/README.md) checks an explicit
[Draft 2020-12](https://json-schema.org/draft/2020-12/json-schema-validation)
subset and emits ordinary SEMAPRAX. It validates reference targets and
expansion costs before emitting code. The resulting program requires no
runtime schema parser or remote resolver. New policies require regeneration
and integration. The [example schema](../scripts/json_schema/envelope.json)
uses local definitions, nested objects, dependencies, conditional branches,
scalar enums, positional arrays and exact numeric constraints.

The [60-case verifier](../scripts/json_schema/verify.py) checks expected
first-failure rules and schema pointers. The compiled C and private Core
Wasm fixture each exercised the complete corpus. One interpreter entry
containing all 60 calls exhausted its normal one-million-step allowance.
Six groups of ten retained that allowance per invocation. We compared the
same groups with and without a decoded first-byte filter on multi-key
objects. Full equality still decides every potential match.

| Interpreter work | Total steps | Largest group |
| --- | ---: | ---: |
| Compare every candidate key | 1,811,747 | 372,973 |
| Skip incompatible first bytes | 1,214,710 | 254,697 |

That saved 33.0% of interpreter steps on this corpus. It is not a
wall-clock measurement. Duplicate detection can still take quadratic
work in the number of object members.

The [token capture](../scripts/json_schema/local.json) counts complete
serialized messages including newlines. One batch contains the same 60
outcomes. The sender either expands the codes into JSON with a rule and
path or transfers one table followed by integer codes. The compact table
reconstructs the exact readable report and checks its original binding.

| Transfer | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| 60 expanded results | 3,133 | 961 | 924 |
| 60 codes, table already held | 150 | 120 | 120 |
| Readable table plus 60 codes | 2,928 | 983 | 917 |
| Compact table plus 60 codes | 2,247 | 797 | 792 |
| Compact table plus ten identical batches | 3,597 | 1,877 | 1,872 |
| Ten expanded batches | 31,330 | 9,610 | 9,240 |

The readable table takes two batches to pay for itself on `o200k_base`.
The compact table saves 17.1% on the first batch and 80.5% across ten
identical batches. A single error may cost less to send in expanded form.
The counts assume a locally retained binding. Transferring the schema
and generated source would separately add 598 and 6,602 `o200k_base`
tokens. The AILANG runtime probes print an entire decoded tree with a
lookup and therefore answer a different question.

## Limits of this evidence

The projects are source examples and the generator is an external tool.
The validator accepts at most 4,096 bytes per instance and 32 open
containers. Unsupported schema features fail generation. Errors identify
a schema location and do not distinguish individual instances of a shared
rule. Regex patterns, arbitrary-precision arithmetic, remote references
and complete Draft 2020-12 conformance are outside the profile. Tests on
one host and a private Wasm fixture establish neither public Web support
nor a general proof of production machine code.

## Branch work

- [#2356](https://github.com/wavect/semaprax/issues/2356) Read exact signed JSON integers from borrowed SEMAPRAX bytes
- [#2357](https://github.com/wavect/semaprax/issues/2357) Audit AILANG 1.2 JSON and schema availability in the actual release
- [#2358](https://github.com/wavect/semaprax/issues/2358) Recognize integral fractions and exponents without floating point
- [#2359](https://github.com/wavect/semaprax/issues/2359) Compile a bounded JSON Schema profile to pure SEMAPRAX
- [#2360](https://github.com/wavect/semaprax/issues/2360) Measure AILANG getInt precision with a decimal reference
- [#2361](https://github.com/wavect/semaprax/issues/2361) Resolve JSON Pointer object paths in pure SEMAPRAX
- [#2362](https://github.com/wavect/semaprax/issues/2362) Reject malformed or partial numeric tokens at the document boundary
- [#2363](https://github.com/wavect/semaprax/issues/2363) Validate nested JSON objects by decoded member names
- [#2364](https://github.com/wavect/semaprax/issues/2364) Check JSON duplicate, Unicode and trailing-data behavior across engines
- [#2365](https://github.com/wavect/semaprax/issues/2365) Traverse JSON arrays with canonical index rules
- [#2366](https://github.com/wavect/semaprax/issues/2366) Qualify exact JSON conversion across three execution routes
- [#2367](https://github.com/wavect/semaprax/issues/2367) Validate array item schemas and cardinality in generated source
- [#2368](https://github.com/wavect/semaprax/issues/2368) Make released JSON observations replayable and token accounted
- [#2369](https://github.com/wavect/semaprax/issues/2369) Match decoded pointer keys and fail closed on ambiguous documents
- [#2370](https://github.com/wavect/semaprax/issues/2370) Bind generated integer constraints to exact decimal semantics
- [#2371](https://github.com/wavect/semaprax/issues/2371) Replay pointer traversal against independent expectations on three backends
- [#2372](https://github.com/wavect/semaprax/issues/2372) Compile local schema definitions with cycle and expansion bounds
- [#2373](https://github.com/wavect/semaprax/issues/2373) Add Boolean composition to checked schema generation
- [#2374](https://github.com/wavect/semaprax/issues/2374) Return compact deterministic schema failure locations
- [#2375](https://github.com/wavect/semaprax/issues/2375) Exercise compiled schemas on interpreter, native C and private Core Wasm
- [#2376](https://github.com/wavect/semaprax/issues/2376) Publish a current AILANG structured data comparison and cost study
- [#2377](https://github.com/wavect/semaprax/issues/2377) Replay identical numeric inputs across AILANG and SEMAPRAX
- [#2378](https://github.com/wavect/semaprax/issues/2378) Validate positional JSON arrays and constrained matches
- [#2379](https://github.com/wavect/semaprax/issues/2379) Compile presence-dependent object constraints
- [#2380](https://github.com/wavect/semaprax/issues/2380) Compile conditional schema branches without leaking failed predicates
- [#2381](https://github.com/wavect/semaprax/issues/2381) Check scalar const and enum exactly in generated validators
- [#2382](https://github.com/wavect/semaprax/issues/2382) Measure when reusing the schema error map saves context
- [#2383](https://github.com/wavect/semaprax/issues/2383) Avoid decoding every property name for every object member
- [#2384](https://github.com/wavect/semaprax/issues/2384) Fit a complete schema error table and first response batch below expanded reports
