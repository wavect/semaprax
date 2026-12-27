# Agent Context v2

Audience: agent and tool authors; compiler contributors.

Use v2 when you need callers, callees, or both. V1 stays the default and keeps
its exact API, CLI behavior, and bytes; an explicit direction selects v2.

Status: implemented additive semantic-query contract.

```text
semaprax context <file|project> <symbol|stable-id>
  --direction forward|reverse|both
  [--depth N] [--max-bytes N] [--max-nodes N]
  [--filters contracts,ownership,effects,types,targets,diagnostics,tests,session_protocol]
```

For a Project, select its directory or `semaprax.toml`. This authenticates the whole
declared source set and emits `semaprax.project-agent-context.v1`, a compact
projection of the existing `semaprax.project-semantic-context.v1` result from
its retained typed cross-file index. The exact Project and graph revisions are
present, and `context_revision` is the digest of that complete underlying
context. The public byte limit applies to the compact bytes actually returned.
The same direction, depth, byte, and node options apply; omitting direction
preserves v1's forward traversal default. Project context covers its six
structural edge families and the calls inside one file, and therefore rejects the single-file `--filters`
option rather than pretending that filter changed the result.

The Project renderer borrows the decoded input fields and bounds its output
buffer by the public byte limit. On overflow it discards the buffered prefix
and counts the remaining escaped bytes to report the complete size. A later
malformed field still fails structural validation. The CLI newline is outside
this limit. The authenticated source and its decoded JSON have separate
storage costs.

To avoid repeating field names on every fact, the compact schema uses closed
positional rows:

- `target`: identity, declaration kind, source path, module;
- `query`: direction, depth, returned maximum bytes, maximum nodes, underlying
  authenticated-context maximum bytes (needed to replay `context_revision`);
- each `nodes` row: identity, node kind, declaration kind, source path, module,
  minimum depth, traversal provenance;
- each `edges` row: edge kind, caller, target, caller path, target path, site,
  expression identity;
- `budget`: used nodes, used edges, used depth.

`truncation` and `frontier` retain their named structures because agents must
inspect them before trusting closure. `authority` is always false. Malformed
compiler-owned input or an output that cannot fit the requested bound fails
closed with `SPX-G004`.

The admitted byte budget is `2048..=16777216`. The lower bound is large
enough for the smallest canonical v1/v2 envelope; longer identities or a
resumable frontier can still require the exact larger budget reported by
`SPX-G004` or by a frontier cursor.

The public Rust surface is `AgentContextDirection`,
`AgentContextV2Options`, and `agent_context_v2_json`. Direction names are
closed, exact, and case-sensitive. Unknown, missing, or duplicated direction
options reject before semantic output.

## Indexed Project edges

For a Project with many repeated calls, request the indexed projection
explicitly. The default Project output remains version 1.

```sh
semaprax context examples/calculator-project calculator.add --indexed --direction both --depth 1 --max-bytes 2048
```

The schema is `semaprax.project-agent-context.v2`. Only the schema name
and the representation of each edge change. An edge has five fields in
order, `[kind, caller, target, site, expression]`. Both endpoints follow
the same rule.

- An integer is the zero-based index of the first node with the exact ID
  and path. Read those fields from columns 0 and 3 of that node.
- A pair `[id, path]` carries the original strings when no such row exists.
  This also preserves a capability edge with a concrete caller path when
  the capability node has no path.

To reconstruct the v1 edge, expand each endpoint, then write
`[kind, caller_id, target_id, caller_path, target_path, site, expression]`.
Keep the original edge order, including repeated calls. Indices apply
only to the accompanying nodes array. The same authenticated context
supplies the query, digests, node order, counts, truncation and frontier.
An index gives no authority. The public byte bound applies to the selected
encoding before its CLI newline. A request can fit in one encoding alone.

The flag takes no argument. A duplicate flag, a file input, Rust index
selection, candidate lookup or Project facet filter is a usage error.

## Traversal

`forward` follows authenticated function and function-template call edges.
`reverse` follows an independently constructed caller index over the same
validated HIR. `both` follows their set union. Generic call-instance edges
target the persistent template; concrete instances remain metadata rather than
separately budgeted facts.

Traversal is breadth-first. The root is first and each depth is ordered by
stable declaration ID across both edge directions. A declaration reached by
multiple paths is emitted once at its minimum depth. Direction provenance is
retained only for paths at that minimum depth.

Every fact contains exact outgoing `calls` and exact `called_by`. The requested
direction alone controls traversal; the other relation is referential closure,
not hidden impact traversal.

## Budgets and two frontiers

V2 retains the v1 byte, node, depth, filter, used-budget, and fail-closed
limits. Its two frontiers have different meanings:

- `frontier` contains only selected-direction nodes omitted by `depth`,
  `max_nodes`, or `max_bytes`. Each entry records its traversal direction.
- `reference_frontier` contains only non-selected relation targets referenced
  by emitted facts. Each entry records `calls` or `called_by` provenance.

`omitted_known_nodes` and `deferred_known_nodes` count traversal omissions
only. `reference_closure.referenced_unselected_nodes` counts the separate
reference frontier. Reference closure is never reported as a truncation
reason.

The non-dangling invariants are separate: every emitted selected-direction edge
targets an emitted fact or `frontier`; every emitted non-selected relation
targets an emitted fact or `reference_frontier`. A target that is already an
omitted traversal node is never duplicated as reference-only.

Every resume entry binds the exact symbol, target, query direction, and a
sufficient byte budget. Depth, node, filter, and direction values remain bound
to the query. V2 validates that every advertised traversal or reference target
can emit its individual fact plus mandatory frontiers within the 16 MiB
contract maximum; permanently unavailable facts reject as `SPX-G004` rather
than producing a non-progressing cursor. Non-byte and reference cursors
conservatively advertise the contract maximum.

## Concrete generic instance ownership

When `types` or `ownership` is selected, a retained generic template fact also
contains `generic_instance_ownership`: the complete revision-bound Graph v34
facts for that template's admitted concrete instances, in the graph's identity
presentation order. The exact signatures, owned-leaf paths, selected cleanup
schema, inventory and plan, loans, and forwarding closure are replayed from
checked HIR. This field is absent when neither filter is selected.

These instances remain metadata inside one template fact rather than additional
traversal nodes. Their complete bytes count toward the ordinary fact budget;
a large instance closure may defer that entire fact or fail with `SPX-G004`.
No partial ownership inventory or cleanup plan is returned as a complete fact.
The same graph facts are available through ordinary Graph v34 and through
ProgramRoot's separately versioned generic-ownership node. The query grants no
execution, mutation, publication, or generic ABI authority.

## Session-protocol kernel reference (issue #206)

`session_protocol` is a sixth filter, unlike the other five: it is
envelope-level, not per-function. When selected, the top-level
`session_protocol_kernel` key carries a bounded summary of this compiler's
built-in `session_protocol` reference-kernel catalog (`model_stream_protocol`,
`resource_transaction_protocol`, `project_agent_session_protocol`,
`database_transaction_protocol`): each
spec's name, declared state set, initial/terminal states, transition count,
and whether `ProtocolSpec::validate`/bounded model-checking accept it. When
not selected, the key is absent -- matching how `generic_instance_ownership`
is present on a template fact only when `types` or `ownership` is selected.
It is listed in `filter_support.included`, since real content is genuinely
emitted when selected (unlike `targets`/`diagnostics`/`tests`, which stay
`unavailable`).

This is declaration-independent reference data, not a fact about the queried
`.spx` program: no declaration in that program is consulted to produce it, no
catalog entry is bound to a `ProtocolSpec` declared in that program. Two real
runtime subsystems run on that kernel's `SessionTable`:
`project_transport::session` and `database_fixture`'s transaction. Earlier
output said no runtime subsystem called into the kernel; this filtered output
was corrected as a factual correction (#297), not a contract change. When the
queried program itself declares a `session protocol` (#297), the object also
carries `declared`, the same bound declaration facts the per-source graph
emits under `session_protocols`; a program without one keeps the unchanged
bytes. The `session_protocol_kernel.note` field carries this same
disclosure so an agent reading raw JSON sees it without this document. See
`src/graph/session_protocol_facet.rs` and
[Session/protocol types v1](SESSION-PROTOCOL-TYPES-V1.md).

## Compatibility and evidence boundary

`source_graph_schema` follows the selected graph contract, including additive
Graph v34 for programs with concrete generic function instances. Agent Context
v1 retains its previous source schema, facts, API, and bytes. The v2 envelope
and traversal rules are unchanged; selecting v34 changes the explicit source
schema and adds instance ownership under the selected filters. Programs without
concrete function instances retain their previous graph selection.

The earlier Graph-v14-backed forward, reverse, and both SHA-256 known answers
remain frozen historical projections:

- forward: `922404133444942ab86607772362098e0f5656add6bea607a890be2bcfe5b7c9`
- reverse: `9a2ebfe569926e67f436379cf2b5c96d510daadd11d0a295ed54903cb612627b`
- both: `4ec8a62a17551e87dc301d08f0a09c6159445757bca6dd9920a7db4e3790ce17`

The additive Graph-v34-backed projection of the same Effects-only fixture has
these forward, reverse, and both known answers. The gate also reconstructs the
historical source-schema projection and verifies all three prior hashes:

- forward: `928e1789312b7e2649b57ba0749440a31447c1a1a2269767592702a78d619f43`
- reverse: `2a91b46760ee702e3d0772dc17a5223767a6326a25cb92d7831fb31c494818df`
- both: `c99e0c8e1042e366abf15b1641ce378f1b94092c2ed3cf553fac4d171d90c5ae`

The earlier local v2 and legacy-v1 gates were 8/8 and 8/8. The full hosted matrix is green
in [run 31397881268, including Ubuntu job
93485198327](https://github.com/wavect/semaprax/actions/runs/31397881268/job/93485198327).

Within `generic_instance_ownership`, `body_reference` and
`contracts.execution_id` identify concrete function-instance nodes in the full
Graph v34 derived from the same exact `source_revision`. The bounded template
context does not embed those concrete bodies or contracts. Resolve those
references in the full graph; they are not local context-node references.

The new generic-instance ownership and authenticated local-loan composition
selectors are included in the independent GEN-05B Linux job. Its successful
exact-commit hosted result is recorded in the
[owning evidence status](CONCRETE-GENERIC-OWNED-BYTE-RECORDS-V1.md); it does not
replace the earlier full Agent Context evidence or promote unrelated queries.

The executable gates cover deterministic JSON parsing, global per-depth order,
minimum-depth cycle handling, generic-template callers, direction-bound
traversal and reference replay, byte/node/depth truncation, permanent
unavailability, CLI confusion, v1 golden preservation, and every current Graph
schema selection. The Project CLI gate additionally proves directory/manifest
byte identity, raw-library fail-closed behavior, unsupported-filter rejection,
exact revision fields, canonical one-line JSON, and a calculator result below
2 KiB, 600 lexical units, and one sixth of the full authenticated Project graph.

V2 traverses call edges only; ownership metadata does not add reverse edges.
It does not claim reverse type, data, ownership,
effect, capability, cleanup, import, target, diagnostic, or test edges; impact
analysis; ranking; repository indexing; persistence; or a graph daemon.
The separate [Semantic Impact v1](SEMANTIC-IMPACT-V1.md) patch-preview contract
reuses the validated persistent-call index without changing this Context v2
schema, behavior, KATs, or nonclaims.
