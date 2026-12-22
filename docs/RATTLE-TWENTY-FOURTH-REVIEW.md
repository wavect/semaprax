# Checked graphs and smaller impact reports

Status: Rattle review for the cases described below.

Audience: Compiler contributors and benchmark maintainers.

21 December 2026 · [Previous review](RATTLE-TWENTY-THIRD-REVIEW.md) · [Graph review guide](../scripts/graph_review/README.md)

[Rattle main](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
remained on its initial release. The latest search returned 214 open
pull requests and 267 open issues. This round examined nine proposed
patches and related reports. They suggest three questions for a system
that gives an agent a small answer backed by a much larger checked graph.

1. Can the reader silently choose one of two incompatible meanings?
2. Which work really needs to run again for each root or each edit?
3. What can the client recover exactly from a bounded response?

## One meaning for every checked field

[Rattle PR #307](https://github.com/anthropics/rattle/pull/307) catches a
duplicate module part at map insertion. [Issue #1451](https://github.com/anthropics/rattle/issues/1451)
describes the same failure for singleton headers. [Issue #1452](https://github.com/anthropics/rattle/issues/1452)
shows why a successful numeric conversion can also lose information.

* [SEMAPRAX #2456](https://github.com/wavect/semaprax/issues/2456).
  The previous reviewer accepted two `nodes` fields and used the last.
  It also accepted a UTF-16 encoding of the module. The shared reader
  now requires bounded UTF-8 bytes and rejects duplicates after unescaping,
  isolated surrogate code points, nonfinite constants, numeric overflow to
  infinity and excessive nesting. This covers the batch envelope and each
  embedded graph. Digests still cover the original bytes. Equivalent Unicode
  spellings can decode equally and retain distinct digests. The
  [admission tests](../scripts/graph_review/test_graph_admission.py)
  include ignored metadata, fresh recomputation and disconnected functions.
* [SEMAPRAX #2457](https://github.com/wavect/semaprax/issues/2457).
  [Rattle PR #303](https://github.com/anthropics/rattle/pull/303)
  adds a missing declaration kind to an inventory. SEMAPRAX's filesystem
  projection checked function names separately from other declarations.
  A record and a function could share an ID. A single owner and expression
  could also describe both a read and a write if the auxiliary facts
  repeated that ambiguity. The new checks reject both cases before
  projecting a root. They distinguish identical expression IDs belonging
  to different owners.

These reproductions modify graph inputs to isolated readers. The live
CLI still obtains its graph from a trusted, explicitly selected compiler.
They do not show that the compiler emits these malformed graphs.

## Sharing work without weakening replay

[Rattle PR #25](https://github.com/anthropics/rattle/pull/25) indexes both
declarations and uses to avoid scanning every declaration on a miss.
[PR #98](https://github.com/anthropics/rattle/pull/98) moves immutable
index calculations out of repeated lookups. [PR #52](https://github.com/anthropics/rattle/pull/52)
removes a redundant check within an idle poll. [PR #61](https://github.com/anthropics/rattle/pull/61)
limits dependency traversal to crates that need specialization work.
The useful distinction is between repeated work on the same input and
rechecking an input that may have changed.

* [#2458](https://github.com/wavect/semaprax/issues/2458).
  A two-function impact probe decoded one module three times and
  analyzed three divisor inventories. [Root review](../scripts/graph_review/review.py)
  now returns its checked declaration index and rows to
  [module policy](../scripts/graph_review/policy.py). Impact needs one
  decode and one analysis per function. Disconnected functions still
  undergo module checks. Repeating the request decodes again. Independent
  compiler reads, digest comparisons and source drift checks remain in place.
* [#2459](https://github.com/wavect/semaprax/issues/2459).
  The [filesystem path reader](../scripts/graph_review/capability_paths.py)
  used to copy an increasingly long path to every discovered function.
  It stores predecessor and depth instead. Sorted breadth-first discovery
  gives the shortest path, then the lexicographically earliest among ties.
  Operations and expression IDs break ties within an owner. The reader
  continues after the first witness so a deep branch can still refuse.
  [Tests](../scripts/graph_review/test_capability_paths.py) compare the
  chosen witnesses against an independent enumeration.
* [#2460](https://github.com/wavect/semaprax/issues/2460).
  The [topology reader](../scripts/graph_review/capability_topology.py)
  counts sites by owner once. Within a snapshot each token has a reverse
  traversal that starts only when a requested root reaches a site.
  Each root still has its own forward reachability. An edge from a
  reachable caller to a function in the shared reverse set is evidence
  of a walk from that root to an operation. This holds through cycles.
  The [reference comparison](../scripts/graph_review/test_capability_topology.py)
  checks alternate routes, unrelated components and root-specific counts.

[Issue #1487](https://github.com/anthropics/rattle/issues/1487) also asks
about retaining incremental state across batches. The reviewed operations
share work only within the current analysis. The
[preview session](../scripts/graph_review/preview_session.py) already
deduplicates byte-identical candidates in first-occurrence order before
asking for a batch. We retained that behavior and its compiler checks.

## Which proposals did not transfer directly

[Rattle PR #172](https://github.com/anthropics/rattle/pull/172) handles
export of withheld definitions. SEMAPRAX impact analysis already refuses
unsupported templates and instances before presenting module coverage.
[PR #292](https://github.com/anthropics/rattle/pull/292) concerns rewrites
inside strings and comments. Impact compares compiler-emitted nodes and
keeps raw source digests, so it needs no source rewriting.
[PR #329](https://github.com/anthropics/rattle/pull/329) covers constant
cycles in additional expression positions. The graph reader uses a checked
direct-call inventory. Its iterative component search covers disconnected
functions, but it makes no claim about constant evaluation. Metadata or
non-function changes conservatively select all requested roots.

## Sending affected roots to an agent

[#2461](https://github.com/wavect/semaprax/issues/2461) adds a
[packed impact brief](../scripts/graph_review/IMPACT.md#packed-impact-brief)
for callers that explicitly opt in. [Rattle issue #1454](https://github.com/anthropics/rattle/issues/1454)
illustrates how combining evidence can lose ordering. Here we retain the
same sorted selected-root prefix. Each changed pair of old and new
witnesses is explicit. A bare ID repeats the previous pair within the
response. The first pair is always explicit. Changing either witness
starts a new run. A client can expand the response back into the named
brief for that prefix. It still needs the full receipt for verification.

## Local measurements

The [reproduction commands](../benchmarks/cross-language-v1/rattle/README.md#local-graph-review-measurements)
use the same local compiler for both revisions of the Python reviewer.
[The driver](../benchmarks/cross-language-v1/rattle/graph_updates.py)
builds two pairs of checked 257-function modules. Each has 128 requested
roots in the bottom layer of a binary call tree. In the first pair one
shared leaf changes. In the second each of the 128 callers changes and
becomes a distinct seed. The test compares complete receipts and named
brief digests against [the parent revision](https://github.com/wavect/semaprax/tree/b801684d637980b451155d8cb141cefda1cb213c/scripts/graph_review)
and checks byte-for-byte reconstruction from the packed result.

| Workload and response | Bytes | o200k_base tokens | Roots in 4,096 bytes |
| --- | ---: | ---: | ---: |
| Shared leaf, default | 19,901 | 6,584 | 21 |
| Shared leaf, packed | 2,208 | 929 | 128 |
| Distinct seeds, default | 18,365 | 6,072 | 23 |
| Distinct seeds, packed | 7,530 | 3,081 | 63 |

Tokens cover all 128 selected rows, their header and final LF under
tiktoken 0.12.0. The independent last column applies a byte budget.
Packing saved 85.9% of tokens for the repeated witnesses and 49.3%
when every pair differed. The distinct case still requires more than
4 KiB to carry every row. The count of omitted rows is explicit.

Median time for five paired impact computations fell from 59.37 to
53.27 ms for the shared leaf and from 64.60 to 56.88 ms for distinct
seeds. These CPython 3.13 measurements include graph decoding, policy,
impact and full receipt encoding. They exclude compilation and briefing.
Small timing differences can vary with host load.

Two separate synthetic traversals isolate algorithm costs. Each starts
with a validated in-memory fixture and checks result digests against
the parent revision.

| Fixture | Metric | Parent | Candidate |
| --- | --- | ---: | ---: |
| 200 shared functions leading to 2,048 tails and one read | Peak additional bytes tracked by tracemalloc during witness projection | 3,846,216 | 522,832 |
| 64 roots calling the same read operation owner | Forward and reverse queue removals | 4,288 | 193 |

The second result consists of 128 forward visits and 65 reverse visits.
It preserves each root's own edge. The first is a Python allocation
measurement and excludes graph construction, input storage and process
overhead.

In the spirit of [Rattle issue #1468](https://github.com/anthropics/rattle/issues/1468),
these comparisons apply only to SEMAPRAX. They give no relative Rattle
performance result or new machine-code correctness guarantee. The changes
are confined to external review and local measurements.
