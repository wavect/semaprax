# Persistent Semantic Workspace Service MCP v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: local MCP hosts, agent clients, compiler contributors, and reviewers
of persistent semantic-service authority boundaries.

This protocol gives an MCP client access to one already authenticated
Persistent Incremental Semantic Workspace Service v1. Run:

```text
semaprax mcp [root] [--all-tools]
semaprax service <project> --mcp
```

Both serve one Project, named by its directory or its `semaprax.toml`. `[root]`
defaults to the current directory.

- `service <project> --mcp` reads and authenticates the Project at startup and
  exits with the diagnostics if it does not check.
- `mcp` starts in any directory, also when it holds no Project or a broken one.
  The first `service__` or `workspace__` call that finds a Project that checks
  opens the workspace. Until then these calls return the diagnostics as text
  with `isError: true`, and the [language tools](#language-tools) work.

- `mcp` lists nine tools: the six language tools, `workspace__status_brief`,
  `workspace__refresh_edits_brief` and `workspace__refresh_receipt`. Its
  `tools/list` reply takes about 3 KB in a session, instead of 11 KB for the
  [complete inventory](#closed-tool-inventory). `--all-tools` serves all 28, as
  `service --mcp` always does. A tool that is not listed cannot be called; its
  name returns the unknown-tool error (`-32602`).

An open workspace is a retained snapshot and never reopens a host path. Only
[`check_project` and `test_project`](#language-tools) read the same Project
from disk again. No method or tool can select another path.
`semaprax service <project>` retains its exact JSON-RPC service transport.

## Register the server

Use the absolute path of the project, because a client may start the server in
another directory. If `semaprax` is not on the client's `PATH`, use its
absolute path too. These formats follow each client's own documentation, read
on 2026-12-22; no client was started to test them.

[Claude Code](https://code.claude.com/docs/en/mcp):

```sh
claude mcp add semaprax -- semaprax mcp /absolute/path/to/project
```

[Codex](https://learn.chatgpt.com/docs/extend/mcp?surface=cli), in
`~/.codex/config.toml`, or `.codex/config.toml` in a trusted project:

```toml
[mcp_servers.semaprax]
command = "semaprax"
args = ["mcp", "/absolute/path/to/project"]
```

[VS Code](https://code.visualstudio.com/docs/copilot/reference/mcp-configuration),
in `.vscode/mcp.json`:

```json
{
  "servers": {
    "semaprax": {
      "type": "stdio",
      "command": "semaprax",
      "args": ["mcp", "/absolute/path/to/project"]
    }
  }
}
```

## Language tools

These six tools come first in `tools/list`. They need no canonical JSON and
answer with plain text, the same text the command line prints. Each has the
annotation `readOnlyHint: true`.

| Tool | Arguments | Answer |
| --- | --- | --- |
| `language_help` | `topic?`, `max_bytes?` | `semaprax help language [topic]`; `codes` or an `SPX-` code selects `help diagnostic` |
| `library_help` | `query?`, `max_bytes?` | `semaprax help library [query]` |
| `check_source` | `source`, `type_detail?` | `verified` and any warnings, or the rows of `semaprax check` with position `source.spx:line:column` |
| `run_source` | `source`, `max_steps?`, `max_bytes?` | `returned <value>` of `main` |
| `check_project` | `type_detail?` | `verified project <name>`, or the rows of `semaprax check` |
| `test_project` | `max_steps?` | The report of `semaprax test` |

`type_detail: true` adds the steps that set an expected type to each type
mismatch, as [`check --type-detail`](TYPE-DETAIL-V1.md#the-detailed-mode) does.

| Limit | Value |
| --- | --- |
| Source text | 262,144 bytes |
| `max_steps` | 1 through 20,000,000; default 1,000,000; `test_project` applies it to each test |
| `max_bytes` of `run_source` | 1 through 67,108,864, the default; counts every byte of owned text the run builds |
| `max_bytes` of the help tools | 256 through 65,536, default 16,384 |
| Topic or query | 256 bytes |
| Any answer | 65,536 bytes |

A longer help text, or a longer list of diagnostics, keeps whole lines and
ends with a line that names the full size.

Diagnostics, a failed run or test, an unknown topic, and wrong or oversized
arguments return `isError: true` with the reason as text, so a model can
correct its call. An unknown tool name or `arguments` that are not an object
return the JSON-RPC error `-32602`.

`run_source` evaluates effect-free modules only. A module with a `permit` is
refused with `SPX-F102`, also when it only writes to standard output. The step
budget bounds the work and `max_bytes` bounds the text; either refusal ends the
run and keeps the session. `test_project` has only the step budget, as
`semaprax test` does.

`check_project`, `test_project` and the opening of a workspace use the
authenticated loader of `check` and `test`. It reads `semaprax.toml` and the inputs it lists. It refuses `..`,
absolute source entries, and links in the root, its parents or its sources.
None of the six tools writes a file, starts a process or opens a connection.

## Framing and lifecycle

Each LF-delimited MCP frame holds one UTF-8 JSON-RPC 2.0 object. Requests are
limited to 64 MiB. Responses are limited to six times the existing 128 MiB
inner-service bound plus 4096 bytes for worst-case JSON escaping and MCP syntax.
The facade reserves full response capacity before dispatch, so a successful
refresh cannot overflow after mutation without a report. The limit bounds
bytes, not general heap use or allocator failure.

The schema identity is:

```text
semaprax.semantic-workspace-service-mcp.v1
```

The lifecycle is closed:

```text
New -> initialize -> AwaitingInitialized
AwaitingInitialized -> notifications/initialized -> Ready
Ready -> tools/list | tools/call
EOF -> terminated
```

`ping` is accepted before or after initialization. Notifications other than a
valid `notifications/initialized` transition have no effect and never invoke a
tool. Repeated initialization, early tool calls, unknown methods, unknown
members, non-object params, over-depth/over-work JSON, noncanonical IDs, raw
newlines, and oversized frames fail closed. Initialization returns MCP version
`2025-11-25`, a fixed server identity, `tools.listChanged: false`, and explicit
authority-free instructions.

## Edit-only sessions

A client that only needs the active revision, byte edits and full
receipt retrieval can request the experimental edit-only profile in
`initialize`. It uses the [MCP 2025-11-25 experimental capabilities field](https://modelcontextprotocol.io/specification/2025-11-25/schema#clientcapabilities).
The capability name and tool selection are specific to SEMAPRAX.

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{"experimental":{"semaprax.edit-tools.v1":{"only":true}}},"clientInfo":{"name":"editor","version":"1"}}}
```

Check for the same `semaprax.edit-tools.v1` object under
`result.capabilities.experimental` before relying on this profile.
An older server might ignore the request. Complete the ordinary
`notifications/initialized` handshake. Then `tools/list` returns exactly
these three tools, in order, with the same schemas as the full catalogue.

1. `workspace__status_brief` reads the revision and latest refresh digest.
2. `workspace__refresh_edits_brief` submits a checked batch of edits.
3. `workspace__refresh_receipt` retrieves the complete latest result.

This selection also restricts `tools/call`. Calling another tool by
name returns the ordinary unknown-tool error (`-32602`). Discovery and
dispatch remain fixed through EOF. Opening another session starts from
its own authenticated Project and does not inherit in-memory edits.

The named capability accepts only the exact object `{"only":true}`.
A malformed selection returns `-32602` without advancing the lifecycle.
Omitting the capability or using unrelated experimental keys preserves
the default catalogue. The profile does not grant filesystem access or
turn a receipt into permission to publish. Its evidence is local to this
branch and separate from historical hosted results.

## Closed tool inventory

`tools/list` has one page. With `service --mcp` or `mcp --all-tools` it returns
the six [language tools](#language-tools) and then these tools in this order:

| MCP tool | Existing service method | Exact arguments |
| --- | --- | --- |
| `service__protocol` | `service/protocol` | `{}` |
| `workspace__status` | `workspace/status` | `{}` |
| `workspace__query` | `workspace/query` | `{query: string}` |
| `workspace__index_query` | `workspace/index-query` | `{query: string}` |
| `workspace__history_query` | `workspace/history-query` | `{query: string}` |
| `workspace__validate_transaction` | `workspace/validate-transaction` | `{transaction: string}` |
| `workspace__validate_transaction_v2` | `workspace/validate-transaction-v2` | `{transaction: string}` |
| `workspace__validate_transaction_v2_workflow` | `workspace/validate-transaction-v2-workflow` | `{steps: [string, ...]}` |
| `workspace__patch_receipt` | `workspace/patch-receipt` | `{transaction, candidate_digest}` |
| `workspace__verify_patch_receipt` | `workspace/verify-patch-receipt` | `{transaction, candidate_digest, receipt}` |
| `workspace__patch_receipt_refusal` | `workspace/patch-receipt-refusal` | `{transaction, requested_candidate_digest}` |
| `workspace__verify_patch_receipt_refusal` | `workspace/verify-patch-receipt-refusal` | `{transaction, requested_candidate_digest, receipt}` |
| `workspace__patch_receipt_evidence_summary` | `workspace/patch-receipt-evidence-summary` | `{transaction, candidate_digest}` |
| `workspace__patch_receipt_evidence_page` | `workspace/patch-receipt-evidence-page` | `{transaction, candidate_digest, evidence_id, handle, cursor, page_size, max_bytes}` |
| `workspace__compare_patch_receipts` | `workspace/compare-patch-receipts` | `{left_transaction, left_candidate_digest, left_receipt, right_transaction, right_candidate_digest, right_receipt}` |
| `workspace__compare_patch_receipt_set` | `workspace/compare-patch-receipt-set` | `{receipts: [{transaction, candidate_digest, receipt}, ...]}` with 2 through 16 entries |
| `workspace__compact_projection` | `workspace/compact-projection` | `{expected_workspace_revision: string, profile: closed compact-v1 profile, encoding: text or binary or model-text, source_path?: retained source label, root?: string, candidate_capsule?: canonical bytes, agent_id?: string}` |
| `workspace__refresh` | `workspace/refresh` | `{expected_workspace_revision: string, manifest: string, sources: [{path: string, source: string}]}` |
| `workspace__refresh_edits` | `workspace/refresh-edits` | `{expected_workspace_revision: string, edits: [{path: string, start: integer, end: integer, text: string}, ...]}` |
| `workspace__status_brief` | `workspace/status-brief` | `{}` |
| `workspace__refresh_edits_brief` | `workspace/refresh-edits-brief` | Same closed arguments and bounds as `workspace__refresh_edits` |
| `workspace__refresh_receipt` | `workspace/refresh-receipt` | `{expected_workspace_revision: string, receipt_digest: string}` |

Each input schema is closed. The query and transaction strings retain their
existing exact-canonical-JSON requirements. Refresh retains canonical manifest,
Project source-count, source identity, source-byte, expected-revision, staged
validation, and atomic generation/cache/index replacement rules. Its `path`
members are Project-relative source identities interpreted by the core, not
filesystem selectors exposed to the MCP host.

Incremental refresh accepts 1 through 256 edits over source bytes already
retained in the active generation. Each path is a retained Project-relative
identity. Start and end are original-source UTF-8 byte offsets from 0 through
16,777,216, with half-open intervals on scalar boundaries. Intervals for each
path have strictly increasing starts and cannot overlap. Entries for different
paths may be interleaved. The underlying service stages all changes and uses
the ordinary in-memory refresh validation and adoption. Excessive counts or total source bytes return `SPX-G549`. Invalid edit shapes or ranges fail with
`SPX-G548` and stale revisions with `SPX-G530`. No MCP edit opens a host path
or changes on-disk files. The forwarded response retains the ordinary refresh
result and authority boundary.

Clients should check `tools/list` for this additive method. Its local
tests are independent of historical hosted evidence. Given the exact
retained calculator source bytes and the latest successful response's
workspace revision, these Python expressions build the `tools/call`
parameters for changing the second argument of `multiply(6, 7)`.

```python
start = app_bytes.index(b"6, 7") + 3
params = {
    "name": "workspace__refresh_edits",
    "arguments": {
        "expected_workspace_revision": revision,
        "edits": [{"path": "src/app.spx", "start": start, "end": start + 1, "text": "8"}],
    },
}
```

Use the [transport rules](PERSISTENT-SEMANTIC-SERVICE-TRANSPORT-V1.md#refresh-from-byte-edits)
for failure ordering and bounds. After success, use the revision inside
the returned inner service result for the next edit.

The brief status result uses `semaprax.workspace-status-brief.v1` and
contains `authority`, `opened`, `workspace_revision` and
`last_receipt_digest`. The latter is null before a successful refresh. A
brief edit response uses `semaprax.workspace-refresh-brief.v1` and contains
`authority`, `workspace_revision`, `receipt_digest` and
`generation_reused`. Both results are authority-free.

If a response is lost, query brief status and use its current revision and
last receipt digest with `workspace__refresh_receipt` to recover the full
latest successful refresh result. A receipt is descriptive, grants no write
authority and cannot recover an older result after a newer refresh. Missing selectors and
mismatched receipt digests fail with `SPX-G548`.
A malformed workspace revision fails with `SPX-G528` and a stale one
with `SPX-G530`. The receipt lookup is read-only. Even a successful
no-op may replace the latest digest. Fetch evidence before the next
refresh. See the [recovery rules](PERSISTENT-SEMANTIC-SERVICE-TRANSPORT-V1.md#brief-replies-and-receipt-recovery)
for session lifetime and ambiguous retries.

Compact projection forwards unchanged through the same inner service
dispatcher. It binds the supplied workspace revision before projection work.
Its source label only selects exact bytes already retained in that
generation, never a host path; its candidate capsule is restored against the
same retained revision. It returns an authority-free compact envelope over
existing kernels, as text or binary hex.

Patch-receipt tools rebuild candidates only from the already retained active
generation and canonical v1 transaction bytes. Verification and comparison
perform the candidate layer's independent replay before comparing receipts.
Evidence paging exposes only compiler-selected retained families and requires
the derived handle and cursor; it never treats an argument as a host path or
external evidence locator. These read-only calls do not append service history.

`tools/call` forwards one private inner request with ID zero. Its MCP result has
one text content item containing the complete existing service JSON-RPC
response and `isError` reflecting the inner response. This deliberately does
not translate, weaken, or fork the service's application diagnostics, result
schemas, digests, revision checks, or refresh rollback behavior.

## Authority and compatibility

Apart from the reads of its one Project described above, the facade creates no filesystem, process, network, home, secret, key, Git,
commit, publication, deployment, socket, listener, watcher, scheduling,
cancellation, multi-client, or durable-state authority. Caller-owned refresh
bytes can replace only the in-memory retained generation after full core
validation; no original source file is rewritten. EOF discards process-local
state.

This surface is additive. It neither imports nor modifies frozen Project Agent
Transport v5 bytes, its MCP catalog, `serve-workspace-mcp`, or any Project/image
protocol schema. It reuses only the independent Persistent Semantic Workspace
Service Transport v1 method boundary.

## Focused evidence

`tests/workspace/mcp_language_tools.rs` drives the language tools through
`semaprax mcp` over real standard input and output: discovery, a success and a
failure of each tool, equality with the command line, oversized and malformed
input, missing and broken Projects, and path escapes through arguments, the
manifest and links.


`tests/workspace/persistent_semantic_service_mcp.rs`, registered in the existing
Workspace harness, covers the lifecycle gate, exact tool catalogue, retained
revision across protocol/status/query, unavailable tools, and a real
`semaprax service <project> --mcp` NDJSON subprocess.

```sh
CARGO_TARGET_DIR=target/persistent-semantic-service-mcp-v1 \
  cargo test --locked -p semaprax --test workspace \
  persistent_semantic_service_mcp --no-fail-fast
```

The two cases pass locally with no failures.
