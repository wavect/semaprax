# AILANG XXIX | New schemas without a compiler per request

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

On 21 December 2026 a fresh SEMAPRAX process validated five documents in
**70 ms** with an installed engine. AILANG took **230 ms** with its default
evaluator and **234 ms** with strict bytecode. The new engine took **7.20 s**
to build once. For a single request starting without an engine, AILANG with
its installed CLI was quicker.

## What changed upstream

[Issue 1888](https://github.com/sunholo-data/ailang/issues/1888) asks for
validation against a schema supplied at runtime. AILANG merged
[PR 2865](https://github.com/sunholo-data/ailang/pull/2865) during this study.
Its [implementation](https://github.com/sunholo-data/ailang/blob/c7f344d909d970eb170830e4e910b526db978bcd/std/jsonschema.ail)
checks the schema once and retains a decoded JSON tree in `Schema(Json)`.
A pure caller can choose `validate`, `isValid` or `validateCompiled` without
launching a tool. This makes the common case of applying one schema to many
model outputs inexpensive. Validation recurses over values, isolates
predicate failures and reports an ordered list of paths, keywords and messages.
The implementation counts Unicode scalars, distinguishes integers from
floating-point numbers and uses RE2 for patterns. It assumes unique object
keys and limits recursion to 64 levels.

The [previous comparison](AILANG-TWENTY-EIGHTH-REVIEW.md) exposed the
largest cost on SEMAPRAX's side. Grouping by schema saved repeated builds
within a process but every new schema still needed its own checked native
program. For #2596 through #2614 we moved schema-dependent work into a
[bounded data plan](../scripts/json_schema/runtime_plan.py). The
[fixed validator](../scripts/json_schema/runtime.spx) runs in pure SEMAPRAX.
A Python host admits raw schemas and maintains one native child across
requests. This lets a client send new schemas without compiler access.
AILANG still offers a more direct in-language interface for decoded values.

| Concern | AILANG at the merge | SEMAPRAX with [v6](../scripts/json_schema/RUNTIME.md) |
| --- | --- | --- |
| Source of truth | Decoded JSON tree | Exact schema and document bytes, bound to the engine and plan |
| Number checks | JInt and JNumber with integral and decimal checks | Bounded exact decimal comparisons and multiples on raw tokens |
| Object traversal | Lookup assumes unique keys | Duplicate-key checks, positions for member names and values |
| Applicators | Includes choices, tuple prefixes, conditions, dependencies and match counts | Same families, tested against the existing compiler route on selected inputs |
| References and patterns | Local references, cycle controls and RE2 | Acyclic local references. Choose v5 for its bounded patterns, bundled resources and supported recursive descent |
| Reporting | Ordered path, keyword and message | Also schema pointer, byte offset and truncation after 64 failures |
| Reuse | A pure schema handle | Prepared bindings and compact packets scoped to checked dependencies |

## Fresh processes on one Apple silicon Mac

Each cell gives the median of three new processes in milliseconds. Each
program ran serially under the [same sandbox profile](../benchmarks/cross-language-v1/ailang/integers/run.sb).
All runs matched the shared validity decisions and ordered instance paths
and keywords. The [capture](../benchmarks/cross-language-v1/ailang/schema-paired/local-comparison.json)
includes individual samples and output digests.

| Workload | AILANG default | AILANG strict bytecode | SEMAPRAX v6 |
| --- | ---: | ---: | ---: |
| Five documents, one schema | 230.2 | 233.7 | 70.4 |
| 128 repetitions of those five in one process | 503.7 | 265.0 | 205.6 |
| 21 documents, six schemas | 241.4 | 240.3 | 76.5 |

The [v1.2.0 CLI](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0)
predates the module. Its driver uses the merged module bytes, changes the
module declaration, adds an import and appends the test program. It
decodes embedded inputs, compiles each schema, checks unknown-keyword
refusal and prints compact observations. SEMAPRAX consumes stdin, checks
the engine and empty-input control, lowers schemas, validates and writes
expanded reports. We checked unknown-keyword refusal separately on SEMAPRAX.
The repeated workload includes the prepared handshake. Staging and result
comparison are outside both timers. Process startup, driver work and output
formats differ. The measurements describe these complete local workflows,
with each engine installed and no attempt to flush operating system caches.
They cannot isolate core evaluator speed or predict another machine's results.

The [build record](../benchmarks/cross-language-v1/ailang/schema-paired/local-build.json)
uses a prebuilt SEMAPRAX 0.11.0 CLI reporting an unknown commit, an existing
emitter and Apple Clang 21. The single build duration covers the builder
through publication, excluding the build of those tools. Their use limits
what these results establish about the current compiler revision.

## Transfer costs and correctness checks

The [SEMAPRAX measurements](../benchmarks/cross-language-v1/ailang/schema-paired/local-runtime.json)
separate table delivery from compact responses. Counts include framing and
use `o200k_base`. Clients retaining the exact schema, engine identity and
helper sources can reconstruct the table.

| Workload | Expanded tokens | Packet tokens | One-time table tokens | First cheaper batch count with tables sent once |
| --- | ---: | ---: | ---: | ---: |
| Five documents | 217 | 80 | 453 | 4 |
| 21 documents | 672 | 169 | 2,521 | 6 |

The break-even calculation assumes identical repeated batches and no other
transfer costs. Expanded output wins for a one-off exchange that must include
tables. These are SEMAPRAX encodings. AILANG's probe emits fewer fields.

- In one separate run, seven schemas and 30 documents yielded byte-identical
  expanded output with v5 and v6, including empty input, malformed UTF-8,
  duplicate keys and an escaped scalar. The v5 run took 29.153 s including
  compilation. The installed v6 path took 0.076 s. Another four schemas and
  15 documents exercised predicates, dependencies, tuple checks and decimals.
- [Four fixed cases](../scripts/json_schema/verify_runtime.py) checked the
  same plan on the interpreter, native C and Core Wasm, including an integer
  above 2⁵³. The interactive command runs locally on the native path.
  These examples do not prove production machine-code correctness.
- The [pinned suite replay](../benchmarks/cross-language-v1/ailang/schema-paired/local-replay.json)
  selected 354 decisions. All 147 executed decisions matched. The remaining
  207 were refused before execution, including 71 from the unevaluated item
  suite, 134 from the unevaluated property suite and two under
  `/not/unevaluatedProperties`. The selection deliberately includes the
  earlier annotation study. Its composition cannot estimate typical client
  coverage. Use [specialization](../scripts/json_schema/ANNOTATIONS.md) for
  those features. This replay checks validity only.

[Reproduce the measurements](../benchmarks/cross-language-v1/ailang/schema-paired/README.md#installed-engine-comparison)
or [install and run the validator](../scripts/json_schema/RUNTIME.md).
The checks were focused. No full quality gate ran.
