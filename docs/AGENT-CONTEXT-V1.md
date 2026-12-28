# Agent context v1

Audience: agent and tool authors; compiler contributors.

Use this default query to inspect one function and its nearby facts without
loading a whole semantic graph. It returns deterministic, bounded UTF-8 JSON.

Status: implemented additive contract. It does not measure model tokens, rank
relevance, analyze the whole repository, or invent facts outside Graph v10-v14.

`semaprax.agent-context.v1` is the exact default CLI projection for:

```text
semaprax context <file> <symbol|stable-id>
  [--depth N] [--max-bytes N] [--max-nodes N]
  [--filters contracts,ownership,effects,types,targets,diagnostics,tests,session_protocol]
```

Add `--direction forward|reverse|both` to select the additive
[`semaprax.agent-context.v2`](AGENT-CONTEXT-V2.md) contract; omitting it retains
the v1 API, CLI behavior, and bytes.

A saved source file queried by the exact persistent ID of a manual Rust
callback uses the separate [callback context](NATIVE-RUST-INTEROP-V1.md#inspect-a-manual-rust-callback)
schema. That read-only view accepts a byte limit. Ordinary function context
on modules containing native Rust imports still refuses incomplete graphs.

Options are closed, single-use, and require canonical decimal integers.
Unknown options and filters, duplicates, missing values, leading-zero numbers,
empty filters, `max_nodes = 0`, and values outside the published bounds fail
before semantic output. Defaults are depth 1, 64 KiB, 256 function facts, and
the four per-function facets shared across Graph v10-v14 (`session_protocol`
is envelope-level and opt-in; it is not in the default set).

## Envelope and budgets

Every result contains schema/source schema, canonical source revision, module,
exact root ID, normalized query, filter support, used budget, truncation and
omission evidence, a stable-ID frontier, and ordered function facts.

`used_bytes` is exactly the returned JSON's UTF-8 byte length and excludes the
CLI newline. `used_nodes` counts emitted function facts. `max_bytes` covers the
complete envelope, frontier, and facts. If the canonical envelope and required
frontier cannot fit, the query fails closed as `SPX-G004`; it never emits an
oversized partial document.

Reasons are `depth`, `max_nodes`, `max_bytes`, and `unavailable_filters`.
`omitted_known_nodes` counts every known omitted function, including a
byte-budget suffix that is deliberately paginated. `deferred_known_nodes`
counts omitted functions not listed in the current frontier;
`omitted_fact_bytes` counts canonical fact payload bytes omitted by budgets.
The first byte-omitted function is always the progress cursor. Every other
byte-omitted direct callee referenced by an emitted fact is also listed, so an
emitted call edge never dangles behind `deferred_known_nodes`. A byte resume
re-roots at the omitted stable ID, retains the depth, node limit, and filters,
and supplies a sufficient `min_bytes`; replaying it emits that individual fact
and exposes its later cursor. This permits an aggregate prefix larger than 16
MiB to paginate while every individual fact page remains bounded. If the
individual fact plus its mandatory direct-callee frontier cannot fit even the
16 MiB contract maximum, the query fails closed as permanently unavailable
instead of emitting a capped, non-progressing cursor. Depth and node frontier
items likewise replay as their stable-ID root. The top-level `resume_contract`
binds these requirements, so a consumer cannot silently change filters or
limits while claiming continuation.

The core `calls` array is intentionally limited to SEMAPRAX function
dependencies, each of which is present as a fact or frontier ID. Import calls
are not exposed as dangling IDs in this contract; their semantic subgraph is a
future facet.

For `semaprax.graph.v14` sources, function facts additionally distinguish
`function_template` from monomorphic `function`. Template facts carry
owner/index parameters plus the exact explicitly referenced concrete instances;
an unused template has an empty instance list. Monomorphic caller facts carry
exact `call_instances` with expression, template, derived instance, and ordered
`i64`/`bool` arguments. These additions do not fabricate a separately budgeted
function fact for each concrete instance. Every result, including a legacy
root, reports the program-wide v14 `source_graph_schema`.

## Filters and limits

Graph v10-v14 support exact compact `contracts`, parameter/result `ownership`,
`effects`, and `types` facets. Each emitted function carries a reference index
for contract value roots and referenced nominal declarations; resource drop
meaning is embedded as a closed strategy rather than an unresolved lifecycle
or import reference. Cleanup, lifecycle, and import subgraphs are intentionally
not claimed by this v1 projection. The current lattice has no target,
diagnostic, or test nodes.
Those names are closed and accepted, but are listed under
`filter_support.unavailable`; no facts are inferred from filenames, CI, or
source text.

`session_protocol` (issue #206) is a fifth, envelope-level filter: when
requested, the top-level `session_protocol_kernel` key carries a bounded
summary (name/states/initial/terminal/transition-count/well-formed/
model-checked, no transition detail) of this compiler's built-in
`session_protocol` reference-kernel catalog; when not requested, the key is
absent, like every other filter-gated field in this envelope. It is listed
under `filter_support.included` because content is genuinely emitted, unlike
`targets`/`diagnostics`/`tests`. This is
declaration-independent reference data, not a fact about the queried `.spx`
program: no declaration is bound to a `ProtocolSpec` in the catalog. The
catalog lists four specs, and two real runtime subsystems
(`project_transport::session` and `database_fixture`'s transaction) run on
that kernel. Earlier output said no runtime subsystem called into the kernel;
that filtered output was corrected as a factual correction (#297), not a
contract change. When the queried program itself declares a `session
protocol` (#297), the object also carries `declared`: one fact per
declaration, bound to its `@id`, source span, and checked HIR `via`
functions; a program without one keeps the unchanged bytes -- see `session_protocol_facet`'s module doc
(`src/graph/session_protocol_facet.rs`) and
[Session/protocol types v1](SESSION-PROTOCOL-TYPES-V1.md).

The legacy Rust `graph::context_json` depth-only slice remains compatible. New
consumers use `graph::agent_context_json` with validated
`AgentContextOptions`. Neither API persists an index; both validate the current
resolved HIR on every query.
