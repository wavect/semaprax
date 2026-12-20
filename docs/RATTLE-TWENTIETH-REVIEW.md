# Editing a retained Project without resending it

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Previous review](RATTLE-NINETEENTH-REVIEW.md) · [Transport contract](PERSISTENT-SEMANTIC-SERVICE-TRANSPORT-V1.md#refresh-from-byte-edits) · [MCP example](PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md#closed-tool-inventory)

A client changing `left + right` to `right + left` in a helper used by
100 callers sent 111 tokens instead of 3,793. Both services returned
the same 1,041-token reply. Counting both directions, the exchange cost
fell **76.2%** on the pinned `o200k_base` tokenizer. For a one-caller
Project the same exchange saved **16.3%**. The unchanged receipt explains
why the benefit depends so much on Project size.

## Upstream evidence and design decisions

[Rattle main](https://github.com/anthropics/rattle/commit/3237c1496bb7566637d2bacf51c67d8c984d4e56)
remained at its initial release. We screened 100 open issues and 100 open
pull requests by recent activity and read six proposed patches. The
proposals describe upstream work in progress. Their performance numbers
cannot predict SEMAPRAX results.

| Upstream finding | Decision for this batch |
| --- | --- |
| [Issue #31](https://github.com/anthropics/rattle/issues/31) describes losing exact proof context when a session is summarized. [Issue #62](https://github.com/anthropics/rattle/issues/62) asks for agent tooling. | Give JSON-RPC and MCP clients a way to refer to the exact bytes that the service already holds. Keep full refresh available for inventory changes. |
| [PR #259](https://github.com/anthropics/rattle/pull/259) records edit facts during module loading and stops collecting unusable identities on uncertain edits. [Issue #97](https://github.com/anthropics/rattle/issues/97) proposes reusing immutable index boundaries. | Resolve edits against one pinned generation. A stale base fails before any source lookup. No mutation or new cross-revision cache is required. |
| [PR #249](https://github.com/anthropics/rattle/pull/249) checks concrete layout, element type, lengths and storage before using packed bytes directly. [PR #220](https://github.com/anthropics/rattle/pull/220) limits faster allocation and switch handling to qualified shapes. | Narrow the redundant validation change to scalar entry linking. Both existing and selected agent lists must be empty. Every other case retains ordinary post-attachment validation. |
| [PR #189](https://github.com/anthropics/rattle/pull/189) limits how many values a person sees while preserving the report's complete evidence. | Reduce repeated request text. Preserve every response byte, including diagnostics, revision, receipt digest and authority fields. |
| [Issue #268](https://github.com/anthropics/rattle/issues/268) and [PR #269](https://github.com/anthropics/rattle/pull/269) show how an unused allocation can disappear in a release test. [PR #198](https://github.com/anthropics/rattle/pull/198) fixes a threshold missed by floating-point arithmetic. | Capture the frames actually written and read. Recount each record from those bytes. Compare integer microseconds with the inclusive 100,000 µs goal before rounding. |

## Where the trust boundary sits

[Issue #1126](https://github.com/wavect/semaprax/issues/1126) changes
[scalar entry linking](../src/workspace_graph.rs). The
[HIR linker](../src/hir/workspace_link.rs) already runs complete validation
before returning a program. Agent selection still pays for its work and
can fail. When both inventories are empty the program is already exactly
the one that was checked. For any nonempty inventory the linker installs
the selection and validates again. Web attachment and other profiles keep
their existing paths. The change grants no reuse to a caller-supplied HIR
or to an earlier revision.

[Issue #1127](https://github.com/wavect/semaprax/issues/1127) adds
`workspace/refresh-edits`. The [adapter](../src/semantic_service_transport/edits.rs)
resolves only authored manifest labels. It checks UTF-8 boundaries and
ordering against the original bytes. A batch can interleave paths and
apply multiple changes per path, including changes in length. It rejects
overlap and computes the aggregate result size before allocating output
strings. The original source inventory, manifest and ordinary staged
refresh determine the new generation. A refusal leaves the service able
to accept the next edit against the same base.

[Issue #1128](https://github.com/wavect/semaprax/issues/1128) exposes
`workspace__refresh_edits` through the [MCP adapter](../src/semantic_service_mcp.rs).
The closed tool schema uses the same edit count and byte bounds. Clients
can discover the tool at runtime. Both protocols update in-memory state
only. A client must know the original UTF-8 bytes to calculate offsets.
A UTF-16 column or a character index can identify a different position.

## Request cost and recovery

For [#1129](https://github.com/wavect/semaprax/issues/1129), the
[driver](../benchmarks/cross-language-v1/rattle/edit_tokens.py) starts
two services on each immutable fixture and matches request IDs. One
receives a canonical manifest and complete sources, the other receives a single
byte-range edit per request. Each sequence submits a malformed expression, accepts
the shared edit, rejects an edit bound to the initial revision, and
restores the original bytes. Both sequences ended at their original
revision. Every corresponding reply matched through the final LF.

| Callers | Valid request bytes, full → edit | Request tokens, full → edit | Reply tokens | Total tokens, full → edit |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 861 → 262 | 324 → 107 | 1,011 | 1,335 → 1,118 |
| 100 | 7,863 → 262 | 3,793 → 111 | 1,041 | 4,834 → 1,152 |

Across all four calls the totals were 3,553 → 2,679 tokens for one caller
and 17,436 → 2,702 for 100. These counts sum separately tokenized
JSON-RPC frames. They exclude opening the session and exclude MCP framing,
tool definitions, model prompts, retries outside the sequence and billing.
The [record](../benchmarks/cross-language-v1/rattle/local-edit-tokens.json)
contains the synthetic sources, frames, digests and vocabulary fingerprint.
The offline recount reapplies the byte edits and checks the receipts and
revision transitions. It cannot authenticate an execution on another host.

## Independent latency measurement

For [#1130](https://github.com/wavect/semaprax/issues/1130) the
[paired driver](../benchmarks/cross-language-v1/rattle/paired_refresh.py)
used **full refresh on both builds** to separate compiler work from the
new wire format. The previous binary matches the preceding review's
candidate hash. Its timings were measured again. Each size used two
resident processes, one refusal and one warmup, then 30 distinct edit
pairs with alternating order. Successful responses and controls matched
for all 66 pairs. The [archive](../benchmarks/cross-language-v1/rattle/local-paired-scalar-refresh.json)
records both executable hashes and all observations.

| Callers | Median, previous → new | p95, previous → new | Faster pairs | New within 100 ms |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 12.106 → 11.537 ms | 13.436 → 12.426 ms | 22/30 | 30/30 |
| 100 | 419.949 → 389.149 ms | 445.441 → 408.295 ms | 30/30 | 0/30 |

On this arm64 Mac, median latency fell 4.7% and 7.3% respectively.
A separate four-second macOS sample at 2 ms intervals captured 1,325
candidate service stacks inside refresh on the large fixture. Entry
linking appeared in 131 of them (9.9%, previously 16.4%). Cleanup context
validation appeared in 778 (58.7%, previously 59.6%). Frames overlap.
Sampling measures where execution was observed, without counting
validation passes or establishing what work can safely be omitted.

## Limits and replay

The large edit still exceeded 100 ms in every measured trial. The server
still materializes complete inputs and performs staged admission. A future
optimization needs to distinguish validation that repeats on unchanged
functions from necessary checks of new call relationships. The response
now dominates small edit exchanges. Any shorter rendering should retain
access to the complete receipt and enforce stale-revision checks.

These measurements compare local SEMAPRAX development builds. They do
not establish a speed or token lead over Rattle, release performance,
multi-host behavior or new machine-code proof coverage. The earlier
[direct comparison](RATTLE-THIRTEENTH-REVIEW.md) addresses a different
expression workload. This batch leaves those proof boundaries unchanged.

See the [replay commands](../benchmarks/cross-language-v1/rattle/README.md#retained-edit-experiments)
and focused [transport](../tests/workspace/persistent_semantic_service_transport.rs),
[MCP](../tests/workspace/persistent_semantic_service_mcp.rs) and
[agent](../tests/workspace/agent_execution.rs) tests. Seventeen workspace tests, fifteen Python tests and the pinned
token recount passed. The previous and candidate compilers also agreed
on exit status and exact output across 20 Project CLI comparisons,
including refusal controls. No full gate ran.

A [later experiment](OPT-FOLLOW-THROUGH.md#can-a-100-caller-edit-finish-in-100-ms)
reached the 100 ms target on 30 of 30 warm edits in an opt-in optimized build.
The timings above remain specific to the earlier profiles.
