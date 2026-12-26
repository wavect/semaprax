# AILANG XIX | Unicode patterns and schema validation at scale

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: agent integrators, language designers and benchmark maintainers.

A client discovered that both an example document and a real delivery failed
their published schema. Business rules had passed. [AILANG issue #1888](https://github.com/sunholo-data/ailang/issues/1888)
gives the keyword counts and a concrete requirement for an independent shape
check. We used those counts to exercise a generator that previously stopped at
64 schema nodes. The new [extended profile](../scripts/json_schema/EXTENDED.md)
compiled a 232-node example without changing the compiler's memory limit.
Its 12 expected results agreed on three local execution routes.

[Release probes](../benchmarks/cross-language-v1/ailang/regex/README.md) · [Independent test suite](../benchmarks/cross-language-v1/ailang/schema-suite/README.md) · [Measured costs](../scripts/json_schema/local-extended.json) · [Previous review](AILANG-EIGHTEENTH-REVIEW.md)

## What AILANG ships

The [v1.2.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
has a pure [regex API](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/regex.ail).
Callers can distinguish a compilation error from a successful search that
finds no match. The [JSON Schema design](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/design_docs/planned/v1_2_0/m-std-jsonschema.md)
is still a proposal. It separates compilation from validation, anticipates
strict unknown-keyword checks and describes ordered errors with instance
pointers. Generating API descriptions from type declarations does not check
incoming documents. The [three commits after the release](https://github.com/sunholo-data/ailang/compare/v1.2.0...d59fb4db2fcfeb245f905586af96839ebec5fb01)
changed none of the relevant library, lexer or regex files.

Two other upstream signals matter when assessing the evidence.
[The controller change](https://github.com/sunholo-data/ailang/pull/2857)
describes the cost of long, silent verification jobs.
[The Windows timing discussion](https://github.com/sunholo-data/ailang/pull/2858)
illustrates why a local run cannot stand in for every host. The SEMAPRAX
replay supports one group at a time and records interpreter steps. These
are local correctness and transfer measurements. No comparable released
AILANG schema validator was available for timing.

## Compare the same characters

The [release driver](../benchmarks/cross-language-v1/ailang/regex/measure.py)
ran 35 modules and two controls in each of ordinary, bytecode and strict
bytecode modes on macOS arm64. Each mode returned 17 matches, 13 nonmatches
and five compilation errors on the primary cases. The three modes share the
Go implementation. Neither the five errors nor the additional controls count
as primary successful patterns.

Two apparent disagreements came from spelling. A literal decomposed
`e` plus U+0301 passed `^.$`. A precomposed pattern also matched a
decomposed subject ending in those two scalars. AILANG's
[source normalization](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/lexer/normalize.go#L24-L35)
combines them before lexing. Spelling the combining mark as an escape
preserved the runtime sequence and both matches became false. A tool
generating source from data needs to preserve this distinction.

SEMAPRAX validates the JSON document first and matches decoded scalar
values. [The direct comparison](../scripts/json_schema/extended_cases.py)
pins the release receipt. All 30 runtime comparisons agreed using the
two scalar-preserving controls. Both systems refused the five malformed
or unsupported expressions. Generated validators also accepted an escaped
supplementary letter and rejected a decomposed string under `^\\p{L}+$`.
The [pattern dialect](../scripts/json_schema/PATTERNS.md) has explicit
automaton limits, a frozen Unicode letter classifier and no backtracking.
RE2 offers more syntax. Dot also differs for CR, U+2028 and U+2029.
Matching these cases establishes no general regex equivalence.

## What changed when we tried independent schemas

The [pinned third-party sample](../benchmarks/cross-language-v1/ailang/schema-suite/README.md)
contains every Draft 2020-12 group from ten selected validation files.
We first admitted 37 groups and matched all 127 instances we could run.
Counting only admitted instances would have hidden three implementation gaps.

| Initial refusal | Resolution | Why the distinction matters |
| --- | --- | --- |
| Six count or length bounds written with a decimal point | Accept exactly integral schema literals within bounds | `2.0` is an integer value. A rounded near-integer must fail. |
| Two alternatives containing an untyped minimum | Compare signed thresholds directly to decimal digits and exponents | `2.5` can satisfy a minimum without being an integer. |
| One negated alternative with a closed set of evaluated properties | Retain every successful branch's property coverage within the assertion | A successful first branch can leave keys for another successful branch to cover. |

The final interpreter replay matched **84 valid and 65 invalid** instances
in 46 independently compiled groups, with zero refused groups. The
[validation vocabulary](https://json-schema.org/draft/2020-12/json-schema-validation)
and [applicator rules](https://json-schema.org/draft/2020-12/json-schema-core)
cover a much wider domain. The profile keeps signed 64-bit integer values,
integral thresholds, scalar constants, local acyclic references and a
restricted form of evaluated-property tracking. It rejects unsupported
keywords, including `format`. It returns one schema location. An agent
needing every failing instance location would need a different diagnostic
interface.

## What made the larger schema fit

The [synthetic schema](../scripts/json_schema/scale.py) matches each published
count, including 193 type uses, 57 required lists, 40 local references and
17 pattern occurrences. It uses 48 object shapes, a shared definition,
one distinct pattern and some Boolean alternatives. The private document,
pattern diversity, branch selectivity and execution frequencies are unknown.
This measures one reproducible shape with substantial reuse.

The compiler first refused the generated project at its static graph budget.
After pooling literals and sharing scalar counting, the static estimate fit
but live graph construction still refused it. [Sharing repeated subtrees](../scripts/json_schema/sharing.py)
removed 187 duplicate rule bodies. The same final schema went from 122,334
to 49,672 bytes before formatting and 49,988 bytes after formatting with
sharing. The unshared version failed admission. The compiler budget stayed
at 134,217,728 charged bytes. This accounting is separate from process RSS.

The error map still has 430 rows. A failed pattern on `id` and the same
failure under `g2` return distinct codes, 418 and 193. A type failure
inside the referenced definition returns code 6. This is why merely
returning the canonical helper's first error would be incorrect.

## Choose a response by reuse

The [local replay](../scripts/json_schema/verify_extended.py) checked all
66 authored documents through the metered interpreter, generated C11 and
a private Core Wasm fixture. It ran the Wasm export twice. The table counts
complete UTF-8 transfers with tiktoken 0.12.0 and `o200k_base`. Interpreter
steps cover the group's whole test entry. Columns after steps are tokens.

| Group | Cases | Steps | Schema | Source | Full table | Codes | Expanded JSONL | Sparse |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Synthetic scale | 12 | 235,278 | 3,000 | 16,075 | 5,671 | 24 | 208 | 163 |
| Members, types and references | 17 | 215,683 | 155 | 3,775 | 318 | 34 | 288 | 164 |
| Evaluated properties | 5 | 90,542 | 38 | 1,626 | 197 | 10 | 73 | 63 |
| Ordinary patterns | 28 | 364,804 | 129 | 5,954 | 250 | 56 | 406 | 176 |
| Unicode letters | 4 | 37,718 | 17 | 6,904 | 172 | 8 | 58 | 65 |

For the scale group, [sparse output](../scripts/json_schema/RESPONSES.md)
saves 45 tokens on first contact, or 21.6%. With `cl100k_base` the same
batch falls from 197 to 160. The full table plus codes beats expanded
JSONL on batch 31 with `o200k_base` and 32 with `cl100k_base`. Against the
sparse format the full table pays off on batch 41 with `o200k_base`.
These thresholds assume identical repeated batches and a stable binding.
For the small letters batch, expanded JSONL is cheaper than sparse output.

Each sparse packet carries its binding. A recipient can display it directly
or verify the mapping against a trusted full report. Fetching that report
adds its transfer cost. Neither encoding authenticates the validation run.
Keep generated source with the compiler and transfer only the diagnostics
needed by the agent. Sending the entire generated module would dominate
the measured costs.

For comparison, AILANG's 35 primary modules consumed 2,070 source tokens
and emitted 169 stdout tokens per mode on `o200k_base`. That format includes
pattern compilation errors, and each module embeds one subject. The SEMAPRAX
columns describe reusable validators and schema diagnostics. Only the
matched decisions support a direct cross-language comparison. The token
savings compare SEMAPRAX encodings.

## Tracked changes

- [#2385](https://github.com/wavect/semaprax/issues/2385) Parse a closed regular expression dialect for schema strings
- [#2386](https://github.com/wavect/semaprax/issues/2386) Probe the actual AILANG regex implementation in all three modes
- [#2387](https://github.com/wavect/semaprax/issues/2387) Bound pattern compilation and eliminate backtracking
- [#2388](https://github.com/wavect/semaprax/issues/2388) Distinguish rejected pattern syntax from successful nonmatches
- [#2389](https://github.com/wavect/semaprax/issues/2389) Pin external Draft 2020-12 schema test vectors for local replay
- [#2390](https://github.com/wavect/semaprax/issues/2390) Match decoded Unicode scalars in generated validators
- [#2391](https://github.com/wavect/semaprax/issues/2391) Add a versioned opt-in schema profile with separate bindings
- [#2392](https://github.com/wavect/semaprax/issues/2392) Audit AILANG Unicode and whole-string matching edge cases
- [#2393](https://github.com/wavect/semaprax/issues/2393) Run third-party schema fixtures through the real SEMAPRAX compiler
- [#2394](https://github.com/wavect/semaprax/issues/2394) Handle substring search, anchors and repeated atoms
- [#2395](https://github.com/wavect/semaprax/issues/2395) Accept type unions and enforce numeric distinctions
- [#2396](https://github.com/wavect/semaprax/issues/2396) Publish pinned replay and token costs for the released matcher
- [#2397](https://github.com/wavect/semaprax/issues/2397) Account for rejected schemas separately from wrong validation
- [#2398](https://github.com/wavect/semaprax/issues/2398) Share generated matchers across repeated JSON constraints
- [#2399](https://github.com/wavect/semaprax/issues/2399) Apply object, array and string keywords by instance kind
- [#2400](https://github.com/wavect/semaprax/issues/2400) Protect conformance evidence against fixture and result drift
- [#2401](https://github.com/wavect/semaprax/issues/2401) Cross-check generated pattern decisions against independent expectations
- [#2402](https://github.com/wavect/semaprax/issues/2402) Enable nested local schema pointers and reference siblings
- [#2403](https://github.com/wavect/semaprax/issues/2403) Support inert schema annotations without permitting silent typos
- [#2404](https://github.com/wavect/semaprax/issues/2404) Compile schema-valued additionalProperties
- [#2405](https://github.com/wavect/semaprax/issues/2405) Check propertyNames against decoded JSON member tokens
- [#2406](https://github.com/wavect/semaprax/issues/2406) Implement patternProperties with overlapping constraints
- [#2407](https://github.com/wavect/semaprax/issues/2407) Qualify generated schema patterns on interpreter, C and Core Wasm
- [#2408](https://github.com/wavect/semaprax/issues/2408) Scale schema compilation past the original 64-node ceiling
- [#2409](https://github.com/wavect/semaprax/issues/2409) Reproduce the reported decision-envelope keyword mix on synthetic data
- [#2410](https://github.com/wavect/semaprax/issues/2410) Publish a current comparative study of schema behavior and costs
- [#2411](https://github.com/wavect/semaprax/issues/2411) Accept exact integral JSON decimal literals in extended schemas
- [#2412](https://github.com/wavect/semaprax/issues/2412) Apply exact integral thresholds to general JSON numbers
- [#2413](https://github.com/wavect/semaprax/issues/2413) Collect property coverage from successful schema alternatives
- [#2414](https://github.com/wavect/semaprax/issues/2414) Share repeated schema subtrees without losing the failing pointer
- [#2415](https://github.com/wavect/semaprax/issues/2415) Support Unicode letter property patterns in checked validators
- [#2416](https://github.com/wavect/semaprax/issues/2416) Send only observed schema diagnostics on the first batch
