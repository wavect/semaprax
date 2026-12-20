# Standalone SEMAPRAX language server

This external Python adapter checks unsaved standalone modules over one
[LSP 3.17](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/)
stdio connection. Configure your editor with an absolute Python 3.11+ path
on a POSIX host, the following arguments and the `semaprax` language ID for
`.spx` buffers. Use a trusted local compiler and a private existing scratch
directory. The example uses explicit shell variables for absolute paths.

```sh
python3 -I -S -B "$REPO/scripts/editor_lsp/server.py" \
  --compiler "$SPX" --scratch "$SSD_TMP" --prewarm
```

`--prewarm` starts the private compiler while loading the protocol. Omit
it to defer launch until the first open. No Python packages are needed.
Stdout is reserved for framed protocol messages. No sockets, workspace
scans, configuration downloads, background builds, source writes or program
execution are part of the server. It treats URIs as opaque document keys.
The host supplies the compiler and scratch space outside the protocol.
The adapter assumes trusted tools and stable paths. It provides no OS sandbox.

## What an editor can request

| LSP method after `textDocument/` | Supported result |
| --- | --- |
| `didOpen`, `didChange` | Complete `publishDiagnostics` for the new version, including an empty list after repair |
| `didSave`, `didClose` | A save needs no recheck. Closing forgets the buffer and clears diagnostics |
| `documentSymbol` | Nested declarations and IDs, or flat locations with container names |
| `selectionRange`, `foldingRange` | Enclosing name and declaration ranges, or multiline declaration folds |
| `definition`, `hover` | Exact declaration names and checked direct calls, with IDs in hover |
| `references` | Named direct calls, optionally including their declaration |
| `documentHighlight` | Ordered declaration and direct uses of a checked function |
| `prepareCallHierarchy` | Snapshot-bound hierarchy item for a function or its direct call |
| `semanticTokens/full`, `semanticTokens/full/delta`, `semanticTokens/range` | Declaration names and checked direct calls in negotiated position units |
| `prepareRename`, `rename` | Checked function rename with a versioned declaration and all direct call edits |
| `formatting` | Canonical formatter edits, after reconstructing the candidate and checking its digest |
| `codeAction` | One complete checked quick fix if the selected diagnostic matches current evidence |

The [compiler outline](../../docs/EDITOR-CALL-SITES-V1.md) includes functions,
records, variants, classes, resources, interfaces and protocols with explicit
IDs. Ask for `hierarchicalDocumentSymbolSupport` to retain the declaration
range and ID in addition to the name range. Hover on a field declaration
shows its owner. No name matching is attempted at unrelated field uses.
Selection accepts up to 256 points and gives a caret outside declarations.
Line folds respect `rangeLimit` up to 4,096. A validated outline is reused
only on the same live document version. A blocked update or mismatched save
discards it. Replacements, close and reopen start with no outline. Edits and
rename are checked independently.

For a compact agent response on stdin use

```sh
python3 -I -B scripts/editor_lsp/compact.py --compiler "$SPX" \
  --scratch "$SSD_TMP" --max-bytes 4096 --id app.main < "$SOURCE"
```

Omit `--id` for all declarations. The UTF-8 JSON line contains
`["semaprax.compact-outline.v1",source_sha256,owner_id_or_null,rows]`.
Rows in preorder hold `[parent_index,kind,id,name,start,end,name_start,name_end]`.
Offsets are half-open UTF-8 byte ranges. The parent is a zero-based row
index or −1 for a projected root. The header preserves the direct owner
ID of a selected child. Missing IDs and budgets too small for the entire
result including LF return failure without a partial answer. The adapter
limits input to 256 KiB and compiler and compact responses to 4 MiB each.

Direct call navigation uses the [checked call-site profile](../../docs/EDITOR-CALL-SITES-V1.md).
In standalone mode it excludes local variables, imports, types, indirect calls
and invalid modules. Unsupported navigation returns no locations. Rename refuses
`main`, unchanged names, capture and collisions. The client must advertise
`workspace.workspaceEdit.documentChanges` to enable rename and quick fixes.
A quick fix needs the original diagnostic, including `data`, in the requested
range. Formatting follows [canonical comments](../../docs/CANONICAL-COMMENTS-V1.md)
and can return a whole-document edit when a byte boundary inside CRLF is
unrepresentable. Always discard formatting responses after a buffer change.
Only the editor can accept or apply an edit.

## Searching and following calls

`workspace/symbol` searches only currently open, unblocked standalone
buffers. A case-insensitive substring of a name or ID selects matches.
The empty query lists every eligible declaration up to the 256-result
limit in URI and source order. The query limit is 4,096 UTF-8 bytes.
A member carries its immediate container name. No query reads a URI.

At a function or call, prepare a hierarchy and pass the returned item
intact to `callHierarchy/incomingCalls` or `callHierarchy/outgoingCalls`.
Results group calls by the other function's stable ID and retain every
`fromRanges` location in source order. The item includes URI, version,
snapshot number, ID and source digest. Edit, close or reopen invalidates
the item. The server joins calls only for an explicitly configured module group.

Semantic tokens label the declaration identifier and distinguish a direct
use by the absence of the declaration modifier. A range includes only
complete tokens inside its half-open span. Positions remain document-relative.
For a full result, keep `resultId` and the integer vector. A delta names
the previous result ID. An unchanged vector produces no edits. A changed
one uses at most one splice in integer units. The server retains only the
current and immediately preceding accepted snapshot's full results.
Unknown baselines get a full vector. Block and close erase both.
There are at most 4,096 declaration and 32,768 call tokens.

An agent needing just one function's callers and callees can run

```sh
python3 -I -B scripts/editor_lsp/neighborhood.py --compiler "$SPX" \
  --scratch "$SSD_TMP" --id app.main --max-bytes 4096 < "$SOURCE"
```

The result is `["semaprax.compact-call-neighborhood.v1",source_sha256,functions,calls]`.
Function rows hold `[id,name,name_start,name_end]` with the requested
function first, then its neighbors in source order. Call rows hold
`[caller_index,target_index,start,end]` in source order. Each recursive
edge appears once. Indexes are zero-based and all ranges are half-open
UTF-8 byte offsets. The 256 KiB source cap and 4 MiB maximum response
budget include all input bytes and the final output LF respectively.
An unknown ID or insufficient space fails without a partial result.

## Explicit module groups

A client opts in at initialization by sending an ordered list of document URIs.

```json
{"initializationOptions":{"semapraxModules":["file:///project/helper.spx","file:///project/main.spx"]}}
```

The list identifies 2–16 open buffers in compiler input order. URIs remain
opaque keys. The server never reads their paths or discovers other modules.
Clients that control document identifiers can use short keys like `mem:p` and
`mem:c` to reduce repeated paths in requests and locations. Keep the keys
stable across the session. Workspace symbol search returns at most 256 results
with group members first in configured order.
The combined UTF-8 source limit is 256 KiB. The checked group profile supports
explicit function imports and direct calls, including the local import alias.
Group navigation, call hierarchy, highlights, document symbols and workspace
symbol search use the current validated group snapshot. Other group commands
that the profile does not support return `null` or `[]` according to the
method. Standalone checks remain available on unrelated buffers.

The group is pending until every configured buffer is open and unblocked.
Opening the provider first publishes a severity 3 `modules-incomplete`
diagnostic indicating that the provider is pending. Opening the consumer
allows a group check and publishes two clean diagnostic notifications in
configuration order when the group is accepted. A subsequent change produces
one publication for each changed version or diagnostics change. A semantic
refusal publishes severity 1 `modules-unavailable` for all open group members;
a blocked or incomplete group publishes severity 3 `modules-incomplete`.
Closing a member publishes its clear first, then updates the remaining group
members. Group diagnostics describe adapter state. They omit the underlying
compiler error details. A new accepted group invalidates prior group-bound
hierarchy items. Unsupported, missing or blocked snapshots provide no group
navigation result.

For an agent, the [compact module context CLI](../../docs/EDITOR-CALL-SITES-V1.md#explicit-module-group-inventory)
accepts the source texts as a JSON `modules` array and returns a request- and
source-bound neighborhood with direct edges, document indexes and aliases.
It does not open source files or apply edits.

## State and limits

- Send `initialize` and `initialized`, then `didOpen` with complete UTF-8
  text and an integer version. Finish with `shutdown` and `exit`. One process
  holds at most 16 open documents of at most 256 KiB apiece.
- Coordinates default to UTF-16. The server honors the first supported
  encoding from `general.positionEncodings`, either UTF-8 or UTF-16.
  Offsets cannot split a scalar or the middle of CRLF. Ranged edits use
  half-open spans. Each range refers to the result of the preceding change.
- A change group has 1–128 entries and an 8 MiB cumulative work bound.
  The server ignores stale versions. It rejects a malformed newer group
  without committing a partial source. A conflicting save also blocks the
  document. After a warning, send a complete replacement with a newer version
  or close and reopen. Relative changes and editor operations remain blocked
  during recovery.
- Frames require one byte-counted `Content-Length` and CRLF headers.
  A UTF-8 VS Code JSON-RPC content type is optional. Headers are limited
  to 4 KiB, bodies to 8 MiB and JSON nesting to 48 levels. Malformed
  transport terminates the connection. Premature exit returns 1, transport
  or compiler failure returns 2, and orderly shutdown returns 0.
- The [checker session](../../docs/DIAGNOSTIC-WRITER-V1.md#interactive-source-checks)
  reanalyzes each snapshot independently, including invalid source. The
  adapter validates the exact request digest and response status, reserves
  a complete 4 MiB reply and rotates at the compiler's frame and byte limits.
  The `--editor-json` mode interleaves verdict arrays with on-demand outline
  and direct-call requests. Both count toward the same rotation limits. It stops on compiler
  failure or a 30-second timeout. Other projections use separate bounded
  compiler calls. Use the matching compiler version for this protocol.

## A compact client-side result

For a caller holding the exact document and version on this connection,
`projection.brief(notification, uri, version, source_bytes, encoding)` returns
one LF-terminated [brief reply](../../docs/DIAGNOSTIC-WRITER-V1.md#choose-a-check-reply).
The projection checks URI, version, severity, code, message shape and
the correspondence between spans and negotiated positions. Each diagnostic
includes a source digest. A clean notification has no diagnostic rows and
relies on the caller's URI and version association. It cannot certify a
source revision. Keep full messages for help text, code actions or replay.

```sh
SPX="$SPX" TMPDIR="$SSD_TMP" python3 -I -B -m unittest discover -s scripts/editor_lsp
```
