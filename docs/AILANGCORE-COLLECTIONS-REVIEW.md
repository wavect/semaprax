# How much work does it take to build a map?

Status: Comparative review.

Audience: language users, compiler maintainers and developers of agent tools.

21 December 2026 · [Reproduction](../benchmarks/cross-language-v1/ailangcore/MAP-PAIR.md) · [SDK study](../benchmarks/cross-language-v1/ailangcore/MAPS.md) · [Previous numeric study](AILANGCORE-NUMERIC-REVIEW.md)

A compiler assigning positions to strings needs one answer for every repeat.
If it sees alpha, beta, alpha and stores each position, the final index has two
keys and alpha points to 2. That simple workload exposes three independent
design choices. Who owns an unfinished index? What order can callers observe?
How much will each insertion cost when keys come in sorted runs?

## Follow the index from source to the released VM

At [AiLangCore/AiLang 4d7b1431](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/README.md),
the [collections contract](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/COLLECTIONS.md) defines six modules.
It explicitly narrows the initial bytecode interface to String keys and
integer values. The [beta.58 release](https://github.com/AiLangCore/AiLang/releases/tag/v0.0.1-beta.58)
ships hash and map in this directory. The other four module names describe
a target. The separate node helpers in core are a different interface.

The [object linker](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/object_linker_constant_plan.aos#L36-L144)
uses [a string index](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/object_linker_string_index.aos)
to translate constants. It builds once, freezes, then looks up relocations
with −1 for a miss. This makes the production consumer more informative
than [a map literal](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/examples/bench/map_create.aos). A literal alone
does not exercise the lifetime of the mutable builder.

We traced the [six wrappers](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/collections/map.aos) through
lowering and linking to instructions 82–87 in actual AiBC. The release
writes a version 2 header while the [bytecode document](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/BYTECODE.md)
says 3. The probe checks the version it decodes. It also distinguishes a
successful compilation from a supported runtime operation. A second finish
compiled, then failed on native AiVM, WASI and Emscripten with exit 3 and
`RUN001` / `AIVM007`. The [capture](../benchmarks/cross-language-v1/ailangcore/maps.json)
records the exact bytes for each host. These are local executions, including
two Node adapters. Neither browser deployment nor a native AiLang code
generator follows from these results. See the upstream [Wasm](https://github.com/AiLangCore/AiLang/issues/10)
and [native](https://github.com/AiLangCore/AiLang/issues/11) discussions.
At inspection there were nine open issues and no open pull requests.

## Port the query, then check the cost

SEMAPRAX passes a unique map owner through updates and borrows it for
reads. No finish operation is needed. A moved owner cannot be read again.
For example, retain the result of `map_set` for the next update. Preserve a
separate membership check whenever a fallback such as −1 is also a legal
value. [Typed maps and sets](STRING-COLLECTIONS-V2.md) accept String, i64
and boolean keys. A caller relying on AiLang's specified insertion order
needs a separate sequence in SEMAPRAX, which visits keys in sorted order.
The released six wrappers do not expose iteration, so the paired results
cannot establish order equivalence.

For duplicate keys choose `map_set` for last-write-wins or `map_add` for a
counter. At capacity, updating an existing key still succeeds if the
value fits. A new distinct key fails with code 1. Adding to an i64
counter past its signed range fails with code 4. Check the range before
moving the owner if the caller needs to recover from overflow.

The interpreter, native executable and Node-hosted Wasm agreed with the
three AiVM routes on eight queries. Empty count returned 0. Replacement
gave count 2 and value 11. Membership gave 1 and 0, fallback gave −5,
stored negative gave −7 and the UTF-8 query gave 17. The last query inserts
both composed and decomposed spellings of café with different values.

| Eight complete entry files | UTF-8 bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| AiLang | 5,255 | 1,464 | 1,460 |
| SEMAPRAX | 2,547 | 855 | 855 |

The difference is 609 o200k_base tokens (41.6%). Each query pays for its
own entry and bindings, including SEMAPRAX stable IDs and an answer record
and the AiLang import. The shared AiLang library would add 325 o200k_base
tokens once if sent in the prompt. Neither runtime is included. These are
source costs for the [paired programs](../benchmarks/cross-language-v1/ailangcore/map_pair.json).
Combining queries into one application would change the totals.

## Make sorted inputs cheaper without penalizing every other update

AiLang specifies expected linear bulk construction and expected constant
lookup. SEMAPRAX keeps a bounded sorted sequence for deterministic traversal.
Previously even an append searched from the middle. Trying the tail first
on every write helped ascending input but added about 8% more comparisons
on mixed and reverse builds. [#2313](https://github.com/wavect/semaprax/issues/2313)
tracks the correction. The interpreter, native emitter and Wasm host use
the previous distinct insertion to choose the first comparison. A hint
cannot authorize a write. The comparison itself bounds the remaining search.
Even a stale hint after removal leaves the result unchanged.

| Input | Previous build comparisons | Adaptive build comparisons |
| --- | ---: | ---: |
| Ascending 1,000 | 7,987 | 999 |
| Descending 1,000 | 8,977 | 999 |
| Mixed 1,000 | 8,584 | 8,596 |
| Ascending 10,000 | 113,631 | 9,999 |
| Descending 10,000 | 123,617 | 9,999 |
| Mixed 10,000 | 118,995 | 119,006 |
| Ascending 65,536 | 917,522 | 65,535 |

For 10,000 ascending keys, replacing the maximum dropped from 13 comparisons
to one. The same replacement after descending construction took 14 instead
of 13. Hit and miss together still took 27 in all three orders. The mixed
build added eleven comparisons at 10,000. The observer counts comparisons
only in the generated JavaScript host. The unmodified package and native
result check the answer independently. The source graphs and core Wasm
bytes match the baseline for each workload.

A descending build still moves a quadratic number of entries. Random
lookups still cost logarithmic comparisons. At AiLang's largest specified
scale of 100,000 distinct keys, all three SEMAPRAX routes refuse the requested capacity
at construction (limit 65,536) with `semaprax.map.v2` code 3. Use a known bound or partition
the index before construction. The experiment establishes neither AiVM
throughput nor wall-clock speedup.

## Reuse a bounded queue and check its arithmetic

For workloads with no key lookup, the [deque](../examples/bounded-deque/README.md)
implements FIFO and stack operations in one owned i64 vector. Construction
initializes the slots once. Each operation writes at most three cells.
Zero capacity is legal, and refusal leaves the queue unchanged. The owner
is an ordinary vector, so clients must treat its representation as opaque.
Use `push_back` to append. After checking for an empty deque, read `front`
and call `pop_front` for FIFO, or read `back` and call `pop_back` for LIFO.
Tests compare both ends with a reference deque, rotate a full 8,190-item
queue and check capacity and ownership errors.

The ring reduces a logical offset modulo capacity only after excluding
zero. The [linked remainder study](../proofs/darwin-remainder/README.md)
checks the signed operation in isolation. Lean relates division and
multiply-subtract to truncating remainder. Z3 checks five paths through
a linked Darwin arm64 wrapper for all operand pairs and entry depths
under the documented machine and runtime assumptions. Native checks
exercise 121 operand pairs and twelve depth cases. The result covers this
one wrapper. The complete deque, compiler and platform remain outside
that theorem.

## OPT implementation record

- [#2296](https://github.com/wavect/semaprax/issues/2296) Implement a bounded FIFO with reusable ring storage
- [#2297](https://github.com/wavect/semaprax/issues/2297) Audit the installed AiLang collection modules against the contract
- [#2298](https://github.com/wavect/semaprax/issues/2298) Support LIFO access without a second collection allocation
- [#2299](https://github.com/wavect/semaprax/issues/2299) Extend signed source evidence to checked remainder
- [#2300](https://github.com/wavect/semaprax/issues/2300) Probe real AiLang map builder lifecycle and key behavior
- [#2301](https://github.com/wavect/semaprax/issues/2301) Avoid binary search on ascending native string map updates
- [#2302](https://github.com/wavect/semaprax/issues/2302) Verify queue ownership and refusal paths on three execution routes
- [#2303](https://github.com/wavect/semaprax/issues/2303) Measure ordered build work against the previous SEMAPRAX compiler
- [#2304](https://github.com/wavect/semaprax/issues/2304) Validate linked arm64 signed remainder through return
- [#2305](https://github.com/wavect/semaprax/issues/2305) Replay AiLang map programs across available VM hosts
- [#2306](https://github.com/wavect/semaprax/issues/2306) Accelerate ordered native typed Map and Set insertion
- [#2307](https://github.com/wavect/semaprax/issues/2307) Compare real SEMAPRAX and AiLang map applications
- [#2308](https://github.com/wavect/semaprax/issues/2308) Refuse drift in remainder proof and replay evidence
- [#2309](https://github.com/wavect/semaprax/issues/2309) Optimize ordered interpreter collection updates
- [#2310](https://github.com/wavect/semaprax/issues/2310) Publish evidence for collection choices and compatibility limits
- [#2311](https://github.com/wavect/semaprax/issues/2311) Reduce ordered Wasm host update work and redundant key copies
- [#2312](https://github.com/wavect/semaprax/issues/2312) Protect ordered update optimization with cross-backend regressions
- [#2313](https://github.com/wavect/semaprax/issues/2313) Adapt map insertion to reverse and mixed key streams
