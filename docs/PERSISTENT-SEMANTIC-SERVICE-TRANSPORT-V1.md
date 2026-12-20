# Persistent Semantic Workspace Service Transport v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: compiler contributors, local tool hosts, agent clients, and reviewers
of process-resident semantic service boundaries.

This transport serves one Persistent Incremental Semantic Workspace Service
v1 through JSON-RPC 2.0 lines in one `semaprax` process. It authenticates one
Project at startup and retains it for the process lifetime. Queries,
transaction validation, and refresh reuse that service instead of creating a
new one per request.

It is a local single-client stdio adapter, not LSP, a socket, daemon, shared
multiprocess service, editor protocol, or durable database. The separately
versioned [MCP facade](PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md) is an additive
framing adapter over this exact session; it does not change this protocol.

## Command and framing

The exact command is:

```text
semaprax service <project>
```

`<project>` is one explicit Project directory or `semaprax.toml`. Startup uses
the existing authenticated Project loader once. After startup, stdin accepts
one UTF-8 JSON-RPC 2.0 request per LF-delimited frame and stdout returns at
most one LF-delimited response per call. EOF and the `shutdown` method end the
process. Notifications return no response; a shutdown notification also ends
the session.

The command has no policy path, output path, cache path, host grants, source
commit flag, network endpoint, or background mode. Invalid CLI grammar exits
with status 2 before starting the service.

## Protocol and lifecycle

`src/semantic_service_transport.rs` owns
`SemanticWorkspaceStdioSession`, `serve_semantic_workspace_stdio`, and:

```text
semaprax.semantic-workspace-service-transport.v1
semaprax.semantic-workspace-service-transport-result.v1
semaprax.semantic-workspace-service-transport-error.v1
```

The closed method order is:

```text
service/protocol
workspace/open
workspace/status
workspace/query
workspace/index-query
workspace/history-query
workspace/validate-transaction
workspace/validate-transaction-v2
workspace/validate-transaction-v2-workflow
workspace/patch-receipt
workspace/verify-patch-receipt
workspace/patch-receipt-refusal
workspace/verify-patch-receipt-refusal
workspace/patch-receipt-evidence-summary
workspace/patch-receipt-evidence-page
workspace/compare-patch-receipts
workspace/compare-patch-receipt-set
workspace/compact-projection
workspace/refresh
workspace/refresh-edits
workspace/refresh-receipt
workspace/open-brief
workspace/status-brief
workspace/refresh-edits-brief
shutdown
```

`service/protocol` reports that order, `authority: false`, no host grants,
limits, and explicit single-process/single-client nonclaims. `workspace/open`
marks the already constructed service ready and returns its exact open-work
receipt. `workspace/open-brief` also opens the session. Query, transaction
validation and refresh require either open method to succeed. `workspace/status` reports whether open occurred and the retained active
generation. A shutdown call returns one final success before termination.

Except for the three brief methods below, a successful semantic response wraps the current service generation's
Project revision, canonical workspace revision, image digest, `authority:
false`, transport/result schemas, and a method-specific payload. The JSON-RPC
request ID is returned by the existing shared codec.

## Exact delegation

`workspace/query` accepts exactly one `query` string containing canonical
Universal Semantic Query v1 JSON. It returns the exact core result value and
its query, payload, and result digests.

`workspace/index-query` accepts exactly one `query` string containing a
canonical retained-index query. It returns the exact bounded core result for
tests covering a stable declaration or functions that can reach a named
effect, plus the query and result digests. Refresh derives the replacement
indexes before the generation/cache/index CAS, so old snapshots retain their
old indexes and active queries reject stale revisions.

`workspace/history-query` accepts exactly one `query` string containing a
canonical, revision-bound service-history query. It returns a bounded page of
successful transaction-validation and refresh outcomes in mutex-serialized
observed-call order. Failed or stale attempts do not append entries; the order
is not a claim about deterministic scheduling between concurrent callers.

`workspace/validate-transaction` accepts exactly one `transaction` string
containing canonical Universal Semantic Transaction v1 JSON. It returns the
exact core impact, review, result, and evidence values and their existing
digests plus the candidate revision. Validation does not adopt the candidate
or change the service generation.

`workspace/validate-transaction-v2` likewise accepts exactly one canonical
Universal Semantic Transaction v2 `ReplaceExpression` string. It returns the
exact v2 impact, review, result, and evidence values with their existing
digests plus the candidate revision. `workspace/validate-transaction-v2-workflow`
accepts the existing bounded ordered v2 step array. Both are validation-only:
they retain a bounded history item but neither adopts, executes, writes, or
publishes the candidate.

The patch-receipt methods accept a canonical v1 transaction string and rebuild
its candidate from the exact active immutable generation before delegating to
the compiler-owned receipt APIs. Receipt verification and comparison replay the
candidate independently before exact byte comparison. A stale transaction
workspace revision fails before candidate derivation. The refusal pair renders
and verifies only an explicit stale-selector refusal. Evidence summary and page
accept only the four compiler selectors and their derived handles/cursors;
they do not accept a path, URL, JSON pointer, or caller-supplied evidence
document. These receipt adapters do not append service history.

`workspace/compact-projection` accepts `expected_workspace_revision`, one
closed Compact Semantic Projection v1 profile, and `encoding` (`text` or
`binary`). The only optional selectors are a retained `source_path` label and
`root` for source-derived profiles, canonical candidate recovery bytes for the
candidate-delta profile, and an admitted `agent_id` for the Agent Definition
profile. The exact expected revision is selected before parsing or recovery.
Source labels match only exact bytes already retained in that Project generation;
they never select host paths. Full graph without a source label compacts the
retained Project semantic graph. The route delegates to existing graph,
task-context, Project API, candidate-delta, and Agent Definition producers,
then returns text or hexadecimal binary with exact metadata. It adds no
semantic producer or authority.

`workspace/refresh` accepts exactly:

- `expected_workspace_revision`;
- exact canonical manifest TOML in `manifest`; and
- an ordered `sources` array of closed `{path, source}` objects.

These are caller-owned bytes, not transport-selected filesystem paths. The
service applies its existing exclusive staged refresh and adopts generation
and semantic cache together only after complete admission and receipt
rendering. The response returns the exact refresh receipt, receipt digest, old
revision, and generation-reuse flag. Stale or invalid refresh leaves the
complete active generation/cache unchanged.

## Refresh from byte edits

Check `service/protocol` for `workspace/refresh-edits`. This additive
method is local to this branch and has separate evidence from the original
v1 baseline. Its only parameters are `expected_workspace_revision` and
`edits`. A client with the current exact source can send a small change
without resending the manifest, unchanged files or surrounding text.

Each of the 1 through 256 edit objects has exactly four fields.

| Field | Meaning |
| --- | --- |
| `path` | Exact existing label in the retained manifest's source list. Bundled dependencies and host paths cannot be selected. |
| `start` | Inclusive unsigned byte offset in the original UTF-8 source. |
| `end` | Exclusive unsigned byte offset in that same source, at least `start`. |
| `text` | Replacement string without NUL. Empty text deletes the selected interval. |

Both ends must fall on UTF-8 scalar boundaries. Equal ends insert at
that position. Within any one path, starts must increase strictly and
intervals must be disjoint. Adjacent ranges are allowed. Different paths
can be interleaved. Offsets never shift to account for earlier edits.
The transport rejects ambiguous batches without sorting or repairing them.

After checking the open session, parameter names and revision string,
the service checks its ordinary refresh preconditions before resolving
any offsets. A stale base returns `SPX-G530` even if the request refers
to a range that has disappeared. Invalid paths, intervals or shapes use
`SPX-G548`. More than 256 edits or more than 16 MiB across all proposed
authored sources use `SPX-G549`. The adapter checks final sizes before
allocating replacement source buffers. The ordinary frontend still
charges and checks the complete dependency closure.

The adapter reconstructs sources in manifest order and calls the same
staged refresh with the held manifest. A successful response includes the
complete ordinary receipt. A refused batch adopts nothing, adds no history
entry and leaves the previous generation available for repair. Request
`workspace/refresh` for manifest or inventory changes. After an ambiguous
transport interruption, check the active revision before resending edits.
For a runnable example see the [MCP tool](PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md#closed-tool-inventory).

## Brief replies and receipt recovery

The following opt-in methods have local branch evidence. Check
`service/protocol` for their presence. Each brief call returns a closed
JSON-RPC `result` with its own `schema` and `authority: false`. The normal
error envelope, diagnostics, request IDs and notification rules still
apply. Brief output changes only the successful projection.

| Method | Parameters | Result |
| --- | --- | --- |
| `workspace/open-brief` | none | Open the session and return the brief status below. |
| `workspace/status-brief` | none | Read status without opening the session. |
| `workspace/refresh-edits-brief` | Identical to `workspace/refresh-edits` | Return a brief acknowledgement after the same complete admission. |
| `workspace/refresh-receipt` | Exactly `expected_workspace_revision` and `receipt_digest` | Return the ordinary full refresh result for the latest matching receipt. |

The `semaprax.workspace-status-brief.v1` result adds `opened` (boolean),
`workspace_revision` and `last_receipt_digest` to `schema` and `authority`.
The last field is null before the first successful refresh. Clients that
need the initial work receipt should call ordinary `workspace/open` before
making any edits. A repeated open does not reset a session.

The `semaprax.workspace-refresh-brief.v1` result adds `workspace_revision`,
`receipt_digest` and `generation_reused` (boolean). Both digest strings
use the ordinary service's lowercase `sha256:` wire form. A successful
edit still renders and hashes the complete core receipt before adoption.
Its digest identifies that receipt, not the acknowledgement or JSON-RPC
frame. The acknowledgement alone cannot establish what changed.

The session keeps **one** refresh receipt. Its canonical JSON is bounded
at 65,536 bytes by the service. Every successful refresh, including a
full refresh or a no-op, replaces the slot. A no-op can produce a
different digest at the same revision. A failure, status read or receipt
lookup never replaces the slot. Lookups require an open session and
append no service history. With both string selectors present, malformed
workspace revisions return `SPX-G528` and stale revisions return
`SPX-G530`. Missing fields, an unavailable receipt and a nonmatching
receipt digest return `SPX-G548`. A read returns the identical ordinary
result under the read request's own ID.

If the response to an edit is lost while the session is alive, read
`workspace/status-brief` first. Use its revision and non-null digest
together for `workspace/refresh-receipt` before sending any further
edits. Compare the recovered old and new identities with the intended
operation. A status read cannot prove that a particular attempt ran.
There is no durable receipt store, retry deduplication or recovery
after process loss. Use ordinary refresh replies when every receipt
must be retained by the client.

## Bounds and failure behavior

A request frame is at most 64 MiB and a response at most 128 MiB. Manifests are
also bounded to 65,536 bytes, source count retains the Project limit, and at
most 64 diagnostics are included in transport error data. Overflow is
rejection, not truncation or partial execution.

Malformed JSON-RPC uses the shared codec's standard protocol errors. Request
overflow uses `-32001`. Application failures use the closed transport-error
schema with `authority: false` and bounded existing Diagnostic JSON:

- `SPX-G548` owns invalid lifecycle, parameters, method, embedded core value,
  and transport service failure;
- `SPX-G549` owns transport manifest/source/document and edit batch capacity; and
- `SPX-G528` through `SPX-G533`, query, transaction, Project, parser,
  verifier, and other core diagnostics retain their existing ownership and
  precedence.

Unknown fields are rejected. Query and transaction inputs remain exact
canonical strings, and refresh accepts no omitted or additional members.

## Authority, persistence, and compatibility

The transport core accepts an already admitted immutable Project and
caller-owned refresh bytes. It has no filesystem, process, network, secret,
key, test, execution, cache-store, commit, Git, publication, or deployment API.
The CLI performs only the explicitly requested startup Project reads; transport
requests cannot select further paths. No successful or failed request rewrites
those files.

State persistence means only that one process retains one in-memory service
generation across requests. There is no durable restart, crash recovery,
multi-client concurrency, external locking protocol, scheduling, cancellation,
watcher, automatic refresh, durable history ledger, or cross-process visibility.

The feature is additive. Frozen Project Agent Transport v5,
`serve-workspace`, `serve-workspace-mcp`, their MCP lifecycle/tool schemas, one-shot
Universal Semantic Workflow CLI, and all Project/image/query/transaction/core
service bytes remain unchanged. This transport and its separately versioned MCP
facade are not aliases or successors to those protocols and add no authority to
them.

## Focused evidence

`tests/workspace/persistent_semantic_service_transport.rs` and
`tests/workspace/persistent_semantic_service_compact_projection.rs`, registered
only in the existing Workspace harness, cover one retained generation across repeated
open/status/query/transaction calls; exact direct-core query and transaction
parity; unchanged and changed refresh with cold equivalence; stale/failed
refresh rollback and old-query staleness; closed protocol/lifecycle,
malformed/unknown/oversized rejection and shutdown; retained Project API compact
projection parity; stale/unknown compact projection refusal; a real long-running
`semaprax service` subprocess; bounded responses; complete unchanged fixture
inventory; and continued frozen v5 protocol identity.

```sh
CARGO_TARGET_DIR=target/persistent-semantic-service-transport-v1 \
  cargo test --locked -p semaprax --test workspace \
  persistent_semantic_service_transport --no-fail-fast
```

The four cases pass on the current checkout.
