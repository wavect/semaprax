# AILANG XX | Structural JSON equality and decimal constraints

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers, agent integrators and benchmark maintainers.

Should a tool accept `[1, 1.0]` as a list of distinct values? JSON Schema
says no. In the released AILANG library those two decoded values compared
unequal. Reversing the order of object members also changed equality.
Two adjacent large decimals had the opposite problem. They became equal
before the comparison even ran.

SEMAPRAX's [structural profile](../scripts/json_schema/STRUCTURAL.md)
now compares the original JSON digits and decoded members. All 36 valid
pairs produced the expected schema decisions. Four invalid inputs failed
the document check. We observed the same results locally in the interpreter,
generated C11 and a private Core Wasm fixture.

[Release measurements](../benchmarks/cross-language-v1/ailang/equality/README.md) · [External corpus](../benchmarks/cross-language-v1/ailang/structural-suite/README.md) · [SEMAPRAX replay](../scripts/json_schema/verify_structural.py) · [Previous review](AILANG-NINETEENTH-REVIEW.md)

## Which comparison applies?

[AILANG v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
ships a [Json algebraic data type](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/json.ail#L10-L21)
with derived equality. Its representation preserves object entries in a
list and distinguishes integer and floating-point constructors. These
are useful distinctions when inspecting a decoder. [JSON Schema instance
equality](https://json-schema.org/draft/2020-12/json-schema-core#section-4.2.2)
answers a different question about numeric values, array positions,
object key sets and corresponding member values.

[Issue #1888](https://github.com/sunholo-data/ailang/issues/1888) describes
a client whose business checks missed structural errors. The
[proposed AILANG evaluator](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/design_docs/planned/v1_2_0/m-std-jsonschema.md#L145-L174)
explicitly calls for dedicated JSON equality. The
[default branch examined](https://github.com/sunholo-data/ailang/tree/d59fb4db2fcfeb245f905586af96839ebec5fb01/std)
still lacked that validator. The open [timing and coverage PR](https://github.com/sunholo-data/ailang/pull/2858)
also concerns the limits of host-specific measurements. This comparison
uses the shipping decoder and equality operator. It cannot determine
the performance or correctness of the proposed evaluator.

## Release experiment

Each of the 40 [fixtures](../benchmarks/cross-language-v1/ailang/equality/fixtures.py)
supplies two JSON texts. The driver records the decoded constructor trees
and the actual comparison, or the side and reason for a decode failure.
A separate [audit](../benchmarks/cross-language-v1/ailang/equality/audit.py)
checks the hand-authored expectations with exact decimals and tagged kinds.
The ordinary, bytecode and strict bytecode modes gave byte-identical
responses in 120 case executions on macOS arm64.

| Valid pairs, per mode | Count | Example |
| --- | ---: | --- |
| Agreement with schema equality | 20 | Arrays distinguish element order. Escaped keys equal their decoded spelling. |
| Unequal when schema values coincide | 10 | `1` and `1.0`, or objects with the same fields in a different order |
| Equal when schema values differ | 5 | `9007199254740992.0` and `9007199254740993.0` |
| Decode error before comparison | 1 | `1e400` and `10e399` |

The [shared decoder](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/eval/json_decode_core.go#L32-L68)
uses integer storage for eligible integer tokens and binary64 otherwise.
Both neighbors remained distinguishable without the decimal point. Adding
`.0` made them indistinguishable. A later equality helper cannot recover
lost digits. For an agent reconciling IDs or checking duplicates, the
input representation therefore matters as much as the comparison rule.

The four separate controls check the admission policy. The release
rejected a trailing comma and trailing data. It accepted duplicate
decoded keys and replaced a lone surrogate. SEMAPRAX rejects all four
before applying any schema rule. These controls are excluded from the
36-pair comparison.

## How SEMAPRAX checks values

The driver inserts the original pair texts into a two-element array.
A failure at `/uniqueItems` means the values compare equal. A zero
result means they differ. A malformed document or out-of-domain exponent
has its own status. Each case checks the exact code, including the first
failure location, before it contributes to a passing run.

1. **Validate the input once.** The scanner checks strict JSON, Unicode,
   duplicate decoded keys and depth. The structural profile then checks
   the magnitude of every written exponent, even on ignored properties.
2. **Compare without rounding.** The [decimal helper](../scripts/json_schema/DECIMAL-VALUE.md)
   compares the sign, decimal order and significant digits with implicit
   zero padding. Zero ignores its sign. An integer can exceed signed
   machine storage. Decimal divisibility reduces a positive coefficient
   using available powers of ten and tracks the mantissa remainder.
3. **Respect the container.** The [equality helper](../scripts/json_schema/EQUALITY.md)
   compares arrays in order. It finds each object key by decoded content
   and checks cardinality. A duplicate-key rejection at entry makes
   that lookup unambiguous. A Boolean never aliases a number.
4. **Separate data from schema execution.** A constant containing
   `{"$ref":"#"}` is an ordinary object. Only admitted schema locations
   can be reference targets. The compiler receives numeric byte literals
   for embedded data. V3 report bindings cover the exact schema, validator,
   reader, both additional helper files and ordered diagnostic map.

The [checked replay](../scripts/json_schema/local-structural.json) includes
17 additional structural cases and 23 numeric cases. The 80 total cases
ran on each local route. The Wasm fixture calls the export twice. Five
independent groups of eight pair checks used 667,687 interpreter steps
in total. Each group ran with the usual limit. Steps include test code
and do not measure native latency.

## The independent test result

The [seven new files](../benchmarks/cross-language-v1/ailang/structural-suite/README.md)
supply 68 applicable Draft 2020-12 groups. Their 142 valid and 159 invalid
instances all agreed with the checked interpreter. The runner preserved
number tokens and checked each failed rule belonged to the tested
property. It excluded 21 groups explicitly confined to earlier drafts.
No selected group was refused. The ten [earlier files](../benchmarks/cross-language-v1/ailang/schema-suite/README.md)
supply separate v2 evidence. The two samples together contain 450
instances across different profiles. The 301 new cases are interpreter
evidence only.

## Token costs and reuse

The same binding and rule map appeared in five separately executed
groups. [Grouped transfer](../scripts/json_schema/GROUPED.md) sends
the binding and dictionary once, keeps each ordered code vector, then
rebuilds the original sparse messages byte for byte. Conflicting
mappings, stale bindings and invalid group sizes fail the transfer.

| SEMAPRAX transfer for 40 pair results | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Expanded JSONL | 1,785 | 545 | 524 |
| Five independent sparse messages | 645 | 355 | 350 |
| One grouped message | 200 | 136 | 135 |
| Codes alone with table already cached | 80 | 80 | 80 |

Using tiktoken 0.12.0, grouping saves 61.7% against the sparse messages
and 75.0% against expanded JSONL in `o200k_base`. The table costs 274
additional tokens if transferred for the first time. Checking packet
mappings against a freshly transferred table costs 410 tokens including
the grouped response. A matching binding alone cannot authenticate a result.

The validator source for the pairs takes 272 `o200k_base` tokens. The
three support files add 4,301 tokens if transmitted. Keep the sources
with the compiler when only the results are needed. The 40 AILANG programs
cost 3,942 source tokens and their responses cost 1,195 tokens per mode.
They include decoded constructor trees and repeat the source harness.
Only the input pairs and comparison decisions are shared. The savings
above compare SEMAPRAX transfers.

## Boundaries for callers

Each validated document and each compact embedded value is limited to
4,096 bytes and 32 container levels. Exponent magnitudes stop at 10,000.
A positive divisor has at most 17 significant coefficient digits after
normalization, with a similarly bounded decimal power. An enum accepts
up to 16 distinct values. Wide object comparisons and checking an array
of distinct elements can cost quadratic work. A resource failure cannot
be treated as a successful validation. For the other admitted keywords
and unsupported combinations, see the [profile](../scripts/json_schema/STRUCTURAL.md).

This is a fixed-schema source generator with first-failure reporting.
It does not supply a complete Draft 2020-12 implementation, every failing
instance path or a proof of production machine-code correctness.

## Tracked changes

- [#2417](https://github.com/wavect/semaprax/issues/2417) Compare decoded JSON string tokens across independent documents
- [#2418](https://github.com/wavect/semaprax/issues/2418) Compare two raw JSON numbers without a float round trip
- [#2419](https://github.com/wavect/semaprax/issues/2419) Compare nested objects independently of insertion order
- [#2420](https://github.com/wavect/semaprax/issues/2420) Measure AILANG derived JSON equality on the shipped release
- [#2421](https://github.com/wavect/semaprax/issues/2421) Recognize mathematical integers outside signed 64-bit storage
- [#2422](https://github.com/wavect/semaprax/issues/2422) Introduce a separately bound structural schema profile
- [#2423](https://github.com/wavect/semaprax/issues/2423) Preserve array order and exact numeric equality recursively
- [#2424](https://github.com/wavect/semaprax/issues/2424) Separate AILANG representation effects from mathematical equality
- [#2425](https://github.com/wavect/semaprax/issues/2425) Check decimal multipleOf with exact bounded arithmetic
- [#2426](https://github.com/wavect/semaprax/issues/2426) Preserve exact decimal literals during schema compilation
- [#2427](https://github.com/wavect/semaprax/issues/2427) Detect duplicate JSON array items by value
- [#2428](https://github.com/wavect/semaprax/issues/2428) Record complete token costs and reproducible equality results
- [#2429](https://github.com/wavect/semaprax/issues/2429) Qualify decimal comparison, integrality and divisibility in generated programs
- [#2430](https://github.com/wavect/semaprax/issues/2430) Allow structural JSON const assertions
- [#2431](https://github.com/wavect/semaprax/issues/2431) Check structural equality contracts on real SEMAPRAX inputs
- [#2432](https://github.com/wavect/semaprax/issues/2432) Handle mixed structural enum choices and empty sets
- [#2433](https://github.com/wavect/semaprax/issues/2433) Protect equality comparison rows against omission and result drift
- [#2434](https://github.com/wavect/semaprax/issues/2434) Wire uniqueItems into checked array validation
- [#2435](https://github.com/wavect/semaprax/issues/2435) Support fractional numeric thresholds in schema validation
- [#2436](https://github.com/wavect/semaprax/issues/2436) Apply decimal multipleOf and mathematical integer types in schema validation
- [#2437](https://github.com/wavect/semaprax/issues/2437) Keep constant data distinct from schema nodes and references
- [#2438](https://github.com/wavect/semaprax/issues/2438) Replay additional complete Draft 2020-12 validation files
- [#2439](https://github.com/wavect/semaprax/issues/2439) Run the structural suite with the real compiler and audit its results
- [#2440](https://github.com/wavect/semaprax/issues/2440) Compare SEMAPRAX decisions directly with AILANG JSON equality
- [#2441](https://github.com/wavect/semaprax/issues/2441) Measure structural schema validation on three execution routes
- [#2442](https://github.com/wavect/semaprax/issues/2442) Publish the next evidence-based AILANG review
- [#2443](https://github.com/wavect/semaprax/issues/2443) Coalesce sparse diagnostics without losing individual validation batches
