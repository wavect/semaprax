# What happens when a map grows to 100,000 keys?

Status: Comparative review.

Audience: language users, compiler maintainers and developers of agent tools.

21 December 2026 · [Reproduction](../benchmarks/cross-language-v1/ailangcore/SCALE.md) · [Previous map study](AILANGCORE-COLLECTIONS-REVIEW.md)

The [AiLang collections contract](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/COLLECTIONS.md)
asks for builders at 1,000, 10,000 and 100,000 entries. We ran a common
string query at all three scales. At 100,000 the released native AiVM
and all three SEMAPRAX routes returned the expected answer. AiVM's two
Wasm packages hit different memory limits on this host. SEMAPRAX needed
two maps to stay within the language's per-collection limit.

## Follow the dependency into the VM

We reviewed [AiLangCore/AiLang at 4d7b1431](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/README.md),
the [beta.58 release](https://github.com/AiLangCore/AiLang/releases/tag/v0.0.1-beta.58)
and the [runtime version pin](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/sdk-runtime.toml). The source and release
were unchanged from the previous review. There were nine open AiLang issues
and no open pull requests at inspection. The [Wasm](https://github.com/AiLangCore/AiLang/issues/10),
[native compilation](https://github.com/AiLangCore/AiLang/issues/11)
and [numeric library](https://github.com/AiLangCore/AiLang/issues/184)
discussions helped set the scope. Earlier reviews cover [diagnostics and project handoff](AILANGCORE-REVIEW.md),
[execution](AILANGCORE-EXECUTION-REVIEW.md), [text](AILANGCORE-TEXT-REVIEW.md)
and [numbers](AILANGCORE-NUMERIC-REVIEW.md).

Two upstream tests answer different questions. The [AiLang smoke test](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/scripts/test-std-collections-map.sh)
drives the module through the compiler with two distinct keys. The separate
[AiVM rc.9 unit test](https://github.com/AiLangCore/AiVM/blob/03fd2993268efa0a61f6d55cb654c9e80cda00cf/tests/unit/collections/test_map_storage.c)
puts 100,000 keys directly into the C runtime, replaces one and checks
lookups. Our experiment connects those levels. A small source program
constructs every key at runtime and executes the same AiBC on three hosts.

The [object linker](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/object_linker_constant_plan.aos#L36-L144)
uses tail recursion to thread mutable construction state through a sequence.
The [released library](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/collections/map.aos) wraps the builder
and frozen lookups. The [VM source](https://github.com/AiLangCore/AiVM/blob/03fd2993268efa0a61f6d55cb654c9e80cda00cf/src/aivm_vm_map.c#L6-L166)
hashes key bytes, probes consecutive slots and checks equality on a hash
match. Before probing, a prospective load of at least 70% triggers doubling.
The VM checks memory admission before allocating and rehashing. Finish marks
the map frozen. The layout favors construction and lookup. This comparison
does not measure hash collision behavior or establish insertion-order
iteration from a surface with no iterator.

## Where the same application succeeds

Each program inserts descending decimal strings, replaces the value for
`200001`, checks that lookup returns 17 and a missing key returns −5,
then returns the distinct count. Only the size literal varies. SEMAPRAX
routes the upper half to a second map. Its interpreter gets a 25-million
step budget. The [SDK](../benchmarks/cross-language-v1/ailangcore/scale_vm.json)
and [SEMAPRAX](../benchmarks/cross-language-v1/ailangcore/scale.json)
captures include tool hashes and separate outcomes.

| Execution route | 1,000 | 10,000 | 100,000 |
| --- | ---: | ---: | ---: |
| Native AiVM | 1,000 | 10,000 | 100,000 |
| AiVM WASI through Node | 1,000 | 10,000 | AIVM011 |
| AiVM Emscripten through Node | 1,000 | 10,000 | Aborted(OOM) |
| SEMAPRAX interpreter | 1,000 | 10,000 | 100,000 |
| SEMAPRAX native executable | 1,000 | 10,000 | 100,000 |
| SEMAPRAX Wasm through Node | 1,000 | 10,000 | 100,000 |

WASI exited 3 during `MAP_BUILDER_PUT_STRING_INT` with a growth error.
Emscripten exited 1 with an allocation abort. The second diagnostic does
not identify the exact allocation. These are local results with default
SDK host settings. Neither failure proves a universal maximum. A single
100,000-entry SEMAPRAX map still returns `semaprax.map.v2` code 3 at creation.

| Complete 100,000-key entry | UTF-8 bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| [AiLang](../benchmarks/cross-language-v1/ailangcore/scale.aos) | 1,451 | 417 | 414 |
| [SEMAPRAX](../benchmarks/cross-language-v1/ailangcore/scale.spx) | 723 | 261 | 261 |

The SEMAPRAX entry uses 37.4% fewer o200k_base tokens even with the two
ranges and the record for aggregate Web lowering. The AiLang entry includes
its import. Adding the library to a prompt once costs another 325 o200k_base
tokens. The languages' runtime implementations are outside the entry totals.

## Preserve sorted ranks while reducing work

The previous compiler predicted the first comparison from the last insert.
That already reduced searches to one comparison after the first key in a
sorted run. It still shifted the whole suffix when inserting at the front.
The interpreter now uses `VecDeque`. Both C profiles use a [shared ring](../src/codegen/native_emit/map_ring.c)
that copies contiguous runs across wrap boundaries. The two JavaScript
hosts append directly to a dense array until an edit would shift entries.
They then share a ring implementation with 16-bit slot IDs. Each entry
stays in its own slot.
Removing an entry frees its slot ID for reuse. Authentication and byte
limits remain local to each host.

| Workload | Previous suffix shifts | New rank shifts | IDs copied at growth |
| --- | ---: | ---: | ---: |
| 10,000 ascending integers | 0 | 0 | 0 |
| 10,000 descending integers | 49,995,000 | 0 | 16,380 |
| 10,000 mixed integers | 24,998,601 | 12,499,979 | 16,380 |
| 100,000 descending strings in two maps | 2,499,950,000 | 0 | 131,064 |

These are logical movements observed in JavaScript. Array engine internals
and byte traffic are outside the counters. Comparison counts, source graphs
and core Wasm bytes matched the previous compiler on every paired build.
The C harness separately counts copies and moves in both native profiles
at two optimization levels. The final Wasm capacity test fills every ID
from 0 through 65,535 and checks every rank after removal and reuse.

## Measure whole processes

The first ring prototype moved JavaScript references one at a time. Its
10,000-key mixed median rose from 80.78 to 105.09 ms, even though half the
shifts disappeared. [#2332](https://github.com/wavect/semaprax/issues/2332)
introduced bulk moves of compact slot IDs. An [additional adjustment](https://github.com/wavect/semaprax/issues/2333) keeps
ascending input dense. The table compares the previous
compiler with this final version in a fresh paired trial.

| Workload | Previous native | New native | Previous Node Wasm | New Node Wasm |
| --- | ---: | ---: | ---: | ---: |
| 10,000 ascending | 8.36 | 8.41 | 76.95 | 76.43 |
| 10,000 descending | 18.10 | 8.23 | 80.68 | 77.89 |
| 10,000 mixed | 13.18 | 11.05 | 81.41 | 82.58 |
| 100,000 strings | 635.32 | 17.27 | 1651.52 | 174.63 |

On the 100,000-string query, native AiVM took 85.29 ms. SEMAPRAX native took
17.27 ms on the same host.

All numbers are median milliseconds over ten fresh sandboxed launches after
one warmup. Startup, loading and execution are included. The [raw observations](../benchmarks/cross-language-v1/ailangcore/scale_times.json)
include both orders and each individual sample. Small differences near
startup cost are inconclusive. The 100,000-key native comparison includes
VM startup for AiLang and a compiled executable for SEMAPRAX. No timing is
assigned to a failed query.

The [repeated-call test](../benchmarks/cross-language-v1/ailangcore/rank_calls.json)
isolates execution inside Node after ten warmups. Each cell below is the
median of forty calls in milliseconds. Both packages ran in the same
process with their order reversed on every round.

| 10,000 integer keys | Previous | New |
| --- | ---: | ---: |
| Ascending | 5.07 | 5.21 |
| Descending | 10.12 | 6.28 |
| Mixed | 9.79 | 9.59 |

The 10,000-key mixed case took 1.17 ms longer in a fresh Node process
and 0.20 ms less in repeated calls. Ascending repeated calls took 0.14 ms
longer. The sample ranges overlap in both cases. The strongest evidence
of a speedup is the large descending workload.

The first bulk-copy trial used a slot ID for every append. It copied
16,380 IDs during growth on ascending input. Deferring the rank array
until a non-tail edit eliminates those copies. A first interior edit
can still take linear time to initialize the ring.

## Choose a layout for the workload

For naturally ordered streams, append or prepend directly. For mixed
ingestion with a known key range, keep nonoverlapping ranges and concatenate
their ranks using each range's live count. The [integer example](../benchmarks/cross-language-v1/ailangcore/range_index.spx)
checks all 100,000 ranks and sums their values after replacement. An
unbalanced partition can fill early. Arbitrary interior edits still have
linear worst-case movement and lookup uses logarithmic comparisons. For
insertion-order traversal, callers must maintain that order separately.

The [optimization contract](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/OPTIMIZATION.md) makes preservation
of checked results a separate requirement. The mixed workload multiplies
a counter by a stride. Our [linked multiplication check](../proofs/darwin-multiply/README.md)
connects a signed 128-bit product to the low word and sign-extension test.
Lean checks the arithmetic. Z3 follows three paths through 85 reachable
instructions of one linked Darwin arm64 function. Execution covers 169
operand pairs and twelve extra entry depths. The assumptions include the
instruction model, calling convention and external runtime. This leaves
the compiler as a whole and the map implementation outside that proof.

## OPT implementation record

- [#2314](https://github.com/wavect/semaprax/issues/2314) Eliminate repeated front shifts in native typed maps and sets
- [#2315](https://github.com/wavect/semaprax/issues/2315) Remove quadratic reverse builds from native String maps
- [#2316](https://github.com/wavect/semaprax/issues/2316) Exercise the released AiLang builder at benchmark scales
- [#2317](https://github.com/wavect/semaprax/issues/2317) Avoid quadratic front insertion in the Wasm collection host
- [#2318](https://github.com/wavect/semaprax/issues/2318) Compare scalable string indexes on shared queries
- [#2319](https://github.com/wavect/semaprax/issues/2319) Check native entry relocation and disposal through growth
- [#2320](https://github.com/wavect/semaprax/issues/2320) Use double-ended sorted map storage in the interpreter
- [#2321](https://github.com/wavect/semaprax/issues/2321) Publish the AiLang scale audit with replay and rejection tests
- [#2322](https://github.com/wavect/semaprax/issues/2322) Establish checked signed multiplication against an independent oracle
- [#2323](https://github.com/wavect/semaprax/issues/2323) Move the shorter side on host removal and middle insertion
- [#2324](https://github.com/wavect/semaprax/issues/2324) Cross-check wrap, growth and eviction on all collection routes
- [#2325](https://github.com/wavect/semaprax/issues/2325) Check linked arm64 multiplication across the signed domain
- [#2326](https://github.com/wavect/semaprax/issues/2326) Add generated host regression coverage for rotated collections
- [#2327](https://github.com/wavect/semaprax/issues/2327) Support a 100,000-key ordered index without raising runtime limits
- [#2328](https://github.com/wavect/semaprax/issues/2328) Make linked multiply evidence replayable and mutation sensitive
- [#2329](https://github.com/wavect/semaprax/issues/2329) Measure comparison and movement costs at bulk collection scales
- [#2330](https://github.com/wavect/semaprax/issues/2330) Apply the same ordered movement bounds to the private Wasm toolkit
- [#2331](https://github.com/wavect/semaprax/issues/2331) Measure real bulk execution latency alongside entry movement
- [#2332](https://github.com/wavect/semaprax/issues/2332) Eliminate the mixed-order Wasm relocation slowdown
- [#2333](https://github.com/wavect/semaprax/issues/2333) Avoid unused rank storage on append-only Wasm maps
