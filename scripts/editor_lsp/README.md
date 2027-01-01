# Standalone SEMAPRAX language server

Enable [checked lint review](LINT_REVIEW.md) with `--lint-review` for unsaved
standalone diagnostics, paged findings, adjacent comparisons and checked fixes.
For frequent edits, [`--resident-lint`](INTERACTIVE.md) shares a single
compiler session and optionally checks only the latest pending version.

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
execution are part of the server. Document keys use exact URI strings.
Project mode also checks for [conflicting local spellings](../../docs/EDITOR-PROJECT-LSP.md).
The host supplies the compiler and scratch space outside the protocol.
The adapter assumes trusted tools and stable paths. It provides no OS sandbox.

## Discover a project

Add `--project "/absolute/path/to/semaprax.toml"` to the server command
to [navigate declared project files](../../docs/EDITOR-PROJECT-LSP.md),
including closed callers. Only the host can select this manifest. The
compiler authenticates it on each project request and checks open replacements
together. The adapter does not follow client paths. A failure to authenticate
withdraws the previous project results. Choose either this mode or a client
module group for one connection.

Add `--project-session` to keep a dedicated checker for
[repeated project requests](../../docs/EDITOR-PROJECT-SESSION-V1.md).
Add `--project-prewarm` alongside `--project-session` to start the dedicated
checker while the server loads. It receives no project request until the normal
lookup, and is reaped on shutdown or setup failure. Add `--project-wide` for
up to 2 MiB of combined source. These switches
require `--project`. To [rename a function](../../docs/EDITOR-PROJECT-RENAME.md),
enable versioned document changes and open each file that needs edits.
To allow edits to closed members from an open buffer, set
`initializationOptions.semaprax.closedFileRename` to `true`.
In standalone mode the same LSP methods support [parameter, local,
field and case renames](../../docs/EDITOR-LOCAL-RENAME.md).

Call hierarchy items bind the disk and candidate revisions, graph and
open member generations. Incoming ranges belong to the caller, including
requires and ensures expressions. Hover shows the declared function name
and persistent identity. Add `--project-contracts` to `--project` for
[full header hover and structured clauses](../../docs/EDITOR-PROJECT-CONTRACTS.md)
via `semaprax/contract`. Highlights stay within one file. See the
[live project tests](test_project_relations.py) for changes to a different
member that invalidate a previously prepared item.

## Client preferences

The server validates the complete initialization request before installing
client preferences. A retry after invalid parameters starts with the same
defaults as a fresh connection.

For hover, list `markdown` and `plaintext` in preference order in
`capabilities.textDocument.hover.contentFormat`. The first supported
choice wins. Omitting the list selects plaintext. An empty list or a list
with no supported choice disables hover. Markdown places the exact text
inside a code fence long enough to contain any backticks or tildes in it.
This applies to standalone documents, module groups and projects.

## Pull diagnostics

Advertise `capabilities.textDocument.diagnostic: {}` during initialization
to receive `diagnosticProvider` and suppress push notifications. The server
still checks each update and keeps its exact diagnostic publication. Clients
without that capability keep the push behavior described below.

For a read-only client, set `initializationOptions.semapraxDiagnosticProfile`
to `"compact"`. Both document and workspace pulls keep the complete message,
severity and range. They omit the producer, compiler code and edit metadata.
This requires pull support and is incompatible with `workspaceEdit.documentChanges`.
Leave the profile unset or use `"full"` for the normal diagnostic fields
and evidence needed by quick fixes.

Send `textDocument/diagnostic` with `textDocument.uri` and optionally the
previous `resultId` as `previousResultId`. A full answer contains `items`.
An unchanged answer returns only `kind` and `resultId`. IDs belong to one
connection. Forget them at reconnect. Each accepted replacement or reopen
gets a new identity, even when the version or diagnostic text repeats.
An invalid update blocks the document until resynchronization. Pulling that
document or a stale version yields `-32801`.

Send `workspace/diagnostic` with `previousResultIds`, an array of at most
16 distinct `{uri,value}` records, initially empty. With `--project` the
limit is 32 to accommodate up to 16 closed project sources alongside
16 unrelated open documents. Reports cover synchronized buffers and
authenticated members in URI order. Closed project members have a null
version. A rejected overlay supplies compiler diagnostics for affected
sources and marks peers unavailable. For a blocked buffer or previous
URI outside the current set, drop the entry on an empty full report
without a result ID. URI strings never trigger filesystem reads. A `partialResultToken` requests
one `$/progress` packet per document followed by one empty final report.
Every packet must fit the 8 MiB frame bound before the first is released.
Tokens are signed 32-bit integers or strings up to 256 UTF-8 bytes.
This is a finite snapshot. Pull again after updates.

In a configured module group, changes to any member also invalidate the
other members' results. `workspace.diagnostics.refreshSupport` enables
`workspace/diagnostic/refresh` requests for group changes. Reply with null.
While a request is outstanding further changes coalesce into one follow-up.
A missing provider leaves an explicit pending diagnostic on its consumers.

## What an editor can request

| LSP method after `textDocument/` | Supported result |
| --- | --- |
| `didOpen`, `didChange` | By default, complete `publishDiagnostics` for the new version, including an empty list after repair |
| `didSave`, `didClose` | A save needs no recheck. Closing forgets the buffer and clears diagnostics |
| `diagnostic` | Negotiated [diagnostic pulls](#pull-diagnostics) with reusable result IDs |
| `completion`, `signatureHelp` | [Checked standalone arguments](../../docs/EDITOR-COMPLETION-LSP.md), configured group assistance, or manifest [signature help](../../docs/EDITOR-PROJECT-LSP.md#signature-help-and-argument-hints), [callee completion](../../docs/EDITOR-PROJECT-LSP.md#checked-callee-completion), [partial callees](../../docs/EDITOR-PROJECT-LSP.md#completing-a-partial-callee) and [missing scalar arguments](../../docs/EDITOR-PROJECT-LSP.md#missing-scalar-arguments) |
| `inlayHint` | Parameter labels for checked scalar calls in a module group or manifest project |
| `documentSymbol` | Nested declarations and IDs, or flat locations with container names |
| `selectionRange`, `foldingRange` | Enclosing name and declaration ranges, or multiline declaration folds |
| `definition`, `hover` | Exact declaration names and checked direct calls, with IDs in hover. Definition also resolves standalone bindings |
| `references` | Named direct calls or standalone binding uses, optionally including their declaration |
| `documentHighlight` | Ordered declaration and uses of a checked function or standalone binding |
| `prepareCallHierarchy` | Snapshot-bound hierarchy item for a function or its direct call |
| `semanticTokens/full`, `semanticTokens/full/delta`, `semanticTokens/range` | Declaration names and checked direct calls in negotiated position units |
| `prepareRename`, `rename` | Checked function or eligible class method rename with a versioned declaration and all direct call edits |
| `formatting` | Canonical formatter edits, after reconstructing the candidate and checking its digest |
| `codeAction` | Checked quick fixes and opt-in [document repairs](#whole-document-repairs) |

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

Hover and definition on an exact field declaration can use the checked
outline without requesting call sites. Direct call navigation uses the
[checked call-site profile](../../docs/EDITOR-CALL-SITES-V1.md).
In standalone mode the server checks class method IDs against their enclosing
class in the outline. Method hovers include the declaring class ID. References,
highlights and call hierarchy use the resolved target even when several
classes declare the same name. The method token and call hierarchy kind are
preserved. Rename requests use fresh compiler evidence, and both sides of
an override refuse preparation and edits. The preview never writes source.
See [method navigation tests](test_method_sites.py) for UTF-8 and UTF-16
queries over the same unsaved CRLF buffer.

Standalone [local navigation](../../docs/EDITOR-LOCAL-RENAME.md#read-only-local-navigation)
resolves checked parameters and immutable lets, including contract uses.
Standalone call navigation excludes imports, indirect calls and invalid
modules. Project references can use a [partial result token](../../docs/EDITOR-PROJECT-LSP.md)
to receive complete sets above 1,024 locations in batches of 64.
Unsupported navigation returns no locations. Rename refuses
`main`, unchanged names, capture and collisions. The client must advertise
`workspace.workspaceEdit.documentChanges` to enable rename and quick fixes.
A quick fix needs the original diagnostic, including `data`, in the requested
range. Formatting follows [canonical comments](../../docs/CANONICAL-COMMENTS-V1.md)
and can return a whole-document edit when a byte boundary inside CRLF is
unrepresentable. Always discard formatting responses after a buffer change.
Only the editor can accept or apply an edit.

### Whole-document repairs

A standalone client can request one versioned edit for the whole buffer.
Advertise both capabilities in `initialize`. The specific action kind opts
in to the compiler's mechanical repairs.

```json
{
  "workspace": {"workspaceEdit": {"documentChanges": true}},
  "textDocument": {"codeAction": {"codeActionLiteralSupport": {
    "codeActionKind": {"valueSet": ["quickfix", "source.fixAll.semaprax"]}
  }}}
}
```

Look for `source.fixAll.semaprax` in the server's
`codeActionProvider.codeActionKinds`. Send `textDocument/codeAction` with
a valid document range and the following context.

```json
{"only": ["source.fixAll.semaprax"], "diagnostics": []}
```

This request uses the current checked publication across the entire document,
even at a single cursor. A client echoing diagnostics must send distinct,
unaltered current rows. The adapter checks the URI, version if supplied,
digest, ranges and diagnostic data. Generic `source.fixAll` never requests
this action. Explicit module groups and host-configured projects do not
negotiate it. The action excludes lint findings, warnings, unknown codes
and mixed action kinds.

The server requests [checked suggestions](../../docs/CANONICAL-COMMENTS-V1.md#checked-repair-suggestions)
within 65,536 response bytes, twelve rounds and 128 edits. It reconstructs
the entire candidate and checks a fresh compiler preview against both digests
and the exact resulting bytes. Missing evidence, unsupported edits and
over-limit batches yield an empty result. On success the client receives
one `WorkspaceEdit.documentChanges` entry for the current version. Apply
all edits together against that version or discard the response. The
adapter never opens the URI or writes the document. See the [negotiation,
refusal and live protocol tests](test_fix_all.py).

## Diagnostic help on hover

Set `initializationOptions.semapraxDiagnosticHelpHover` to `true` to show
compiler diagnostic help through `textDocument/hover` for standalone buffers.
The fallback applies only when semantic hover has no answer. It uses the
current unblocked document's exact source-bound publication, chooses the
smallest containing diagnostic span with help, and uses the client's negotiated
hover format. A stale version, missing help, changed publication or invalid
position returns no fallback. Project and module-group members retain their
existing hover behavior. The fallback provides information only and offers no repair.
The option defaults to `false`.

## Searching and following calls

Outside project mode, `workspace/symbol` searches only currently open, unblocked standalone
buffers. A case-insensitive substring of a name or ID selects matches.
An empty query matches every eligible declaration. The query limit is
4,096 UTF-8 bytes.
A member carries its immediate container name. No query reads a URI.
A `partialResultToken` requests complete results in `$/progress` arrays of at
most 64 symbols followed by an empty final result. This mode merges verified
project, group and standalone sources in URI and position order. It refuses
unavailable or stale snapshots, more than 4,096 matches, and responses over
8 MiB before emitting any progress. Without the token the existing 256-result
limit and response order remain unchanged.

At a function or call, prepare a hierarchy and pass the returned item
intact to `callHierarchy/incomingCalls` or `callHierarchy/outgoingCalls`.
Results group calls by the other function's stable ID and retain every
`fromRanges` location in source order. The item includes URI, version,
snapshot number, ID and source digest. Edit, close or reopen invalidates
the item. The server joins calls for an explicitly configured group or authenticated project.
For authenticated projects, pass a `partialResultToken` with the item to
request up to 4,096 caller or callee groups in batches of 64. Each group
keeps all its locations. A changed project invalidates the item before
progress begins. See the [limits and snapshot rules](../../docs/EDITOR-PROJECT-LSP.md).

Semantic tokens label the declaration identifier and distinguish a direct
use by the absence of the declaration modifier. A range includes only
complete tokens inside its half-open span. Positions remain document-relative.
For a full result, keep `resultId` and the integer vector. A delta names
the previous result ID. An unchanged vector produces no edits. A changed
one uses at most one splice in integer units by default. The server retains only the
current and immediately preceding accepted snapshot's full results.
Unknown baselines get a full vector. Block and close erase both.
There are at most 4,096 declaration and 32,768 call tokens.

Set `initializationOptions.semapraxSparseTokenEdits` to `true` for
standalone or group deltas with up to 64 splices. Each start counts
integers from the original vector. Apply edits from last to first.
The server splits equal-length replacements at gaps of at least 24
unchanged integers only when the compact JSON is smaller. A size change
uses a single splice. Group updates retain the same peer checks.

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
The combined UTF-8 source limit is 256 KiB. The default `direct` profile
uses the existing `modules` compiler request. To include function values
and compiler diagnostics, set `semapraxModuleProfile` to `"review"` next
to `semapraxModules` in `initializationOptions`. This requires a compiler
supporting `moduleReview`. The selected profile stays fixed for the session.
Calls through locals follow immutable aliases and branches. An ambiguous call
offers [all its targets](../../docs/EDITOR-CALL-SITES-V1.md#module-review-and-checked-rename),
and a callback parameter is reported as dynamic. Bind each imported function to
an immutable local in the outer function body before a branch selects it.
Closures fail closed.
Local alias spelling is retained.
Group navigation, call hierarchy, highlights, document and workspace symbols,
semantic tokens, selection and folding ranges, and checked rename use the
current validated group snapshot. Unsupported group commands return `null` or
`[]` according to the method. Standalone checks remain available on unrelated
buffers.

The group is pending until every configured buffer is open and unblocked.
Opening the provider first publishes a severity 3 `modules-incomplete`
diagnostic indicating that the provider is pending. Opening the consumer
allows a group check and publishes two clean diagnostic notifications in
configuration order when the group is accepted. A subsequent change produces
one publication for each changed version or diagnostics change. A semantic
refusal publishes severity 1 `modules-unavailable` for all open group members;
a blocked or incomplete group publishes severity 3 `modules-incomplete`.
Closing a member publishes its clear first, then updates the remaining group
members. On refusal, source-mapped compiler errors are published on their
identified buffer where available, alongside the group-state diagnostic.
Unlocated group errors can inform the group-state message; locations are never
guessed. The review receipt carries at most 16 bounded diagnostics. A new
accepted group invalidates prior group-bound hierarchy items. Unsupported, missing or blocked snapshots provide no group
navigation result.

Group semantic tokens mark declaration names, import aliases, direct calls,
function references and admitted indirect-call variables. A range includes
only complete tokens. Full and delta result IDs bind the group snapshot and
encoding; a changed peer or unavailable baseline falls back to a full result.
Function folds cover multiline AST spans, bounded by the negotiated fold limit
(up to 4,096). Selection ranges accept at most 256 positions and return the
function name and enclosing function where applicable, or a caret elsewhere.

With versioned workspace edits enabled, prepare rename and rename can select a
function declaration, its import alias, a direct call or a function reference.
Renaming the provider changes its declaration and uses with the same spelling,
including identically named imports. Custom aliases and their uses stay intact.
Selecting a custom alias changes that alias and its uses only. An indirect
call through a local variable is never renamed as a function name. `main`,
unchanged names, invalid identifiers and collisions are refused. The adapter
rechecks the complete candidate group and compares the shifted inventory
before returning all edits for touched buffers as versioned `documentChanges`.
The client must discard these edits if any group member changes.

To request a provider rename over stdin, run

```sh
python3 -I -B scripts/editor_lsp/module_rename.py --compiler "$SPX" \
  --scratch "$SSD_TMP" --direct-only --id lib.score --name estimate --max-bytes 4096 < modules.json
```

The JSON input is `{"modules":["source one","source two"]}`. The CLI targets
the provider identity and returns one LF-terminated array:
`["semaprax.module-rename.v1",source_sha256s,candidate_sha256s,id,replacement,edits]`.
Each digest is the full `sha256:`-prefixed lowercase hexadecimal digest in
module order; edit rows are `[doc,start,end,replacement]`, sorted by document
and original UTF-8 byte offset. The complete candidate is checked before any
output. `--max-bytes` includes LF and is capped at 4 MiB; refusal returns no
partial result. The CLI neither opens source paths nor writes or applies edits.

Omit `--direct-only` to request the review profile. Add `--packed` to
select [group digests and absolute offsets](../../docs/EDITOR-CALL-SITES-V1.md#packed-rename-plans).
Recheck both group digests before applying a plan.

For an agent, the [compact module context CLI](../../docs/EDITOR-CALL-SITES-V1.md#explicit-module-group-inventory)
accepts the source texts as a JSON `modules` array and returns a request- and
source-bound neighborhood with direct edges, document indexes and aliases.
It does not open source files or apply edits.

### Call assistance

With [explicit module groups](#explicit-module-groups) enabled, place the
cursor inside a verified call for signature help, request inlay hints over
a range to label arguments, or invoke completion on the existing function
name. For example, if `compute` imports `core.score`, signature help uses
`compute` in its label and `core.score` as documentation. The completion
list contains alternative bindings that pass a fresh group check. Read the
suggested function's contract before accepting a replacement.

This works on complete, checked buffers with explicit scalar signatures.
Incomplete code can yield no suggestions. A rejected or missing peer also
clears assistance. The [wire contract](../../docs/EDITOR-CALL-SITES-V1.md#call-assistance-in-explicit-groups)
defines limits, positions and refusal behavior.

For an agent, supply the same module texts with a `queries` array. Each
pair identifies one buffer and an original byte offset inside the call.
This [example request](../../benchmarks/cross-language-v1/ailang/assistance/README.md#query-two-arguments)
uses two positions and one compiler submission.

```sh
python3 -I -S -B scripts/editor_lsp/call_context.py --compiler "$SPX" \
  --scratch "$SSD_TMP" --max-bytes 4096 < queries.json
```

## State and limits

- Send `initialize` and `initialized`, then `didOpen` with complete UTF-8
  text and an integer version. Finish with `shutdown` and `exit`. One process
  holds at most 16 open documents of at most 256 KiB apiece.
- Coordinates default to UTF-16. The server honors the first supported
  encoding from `general.positionEncodings`: UTF-8, UTF-16 or UTF-32.
  UTF-32 columns count Unicode scalar values; they do not count grapheme
  clusters or terminal display cells.
  Offsets cannot split a scalar or the middle of CRLF. Ranged edits use
  half-open spans. Each range refers to the result of the preceding change.
- A change group has 1–128 entries and an 8 MiB cumulative work bound.
  The server ignores stale versions. It rejects a malformed newer group
  without committing a partial source. A conflicting save also blocks the
  document. When a standalone buffer becomes blocked, push clients receive
  a `window/logMessage` warning followed by one empty `publishDiagnostics`
  for that URI. The clear omits `version` because the new text is unverified.
  Further rejected edits warn without repeating the clear. Pull clients
  receive the warning alone. Send a complete replacement with a newer version
  or close and reopen. Relative changes and editor operations remain blocked
  during recovery.
- Frames require one byte-counted `Content-Length` and CRLF headers.
  A VS Code JSON-RPC content type is optional. Its optional charset accepts
  case-insensitive `utf-8` or `utf8` as a token or quoted string. Only
  spaces and tabs are accepted around its separator and equals sign.
  Other or repeated parameters are rejected. Headers are limited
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

## Optional parse-only advisory

`--resident-lint --parse-advisory /absolute/path/to/helper` opts into a
separate local helper for semantically rejected, syntactically complete
standalone buffers. Compile the helper from this checkout against a matching
private build's `semaprax` and `serde_json` rlibs, then supply its absolute
path. It reads the captured buffer on stdin and returns its exact source with
the results; the adapter rejects drift, malformed spans and excess findings.

`SPX-EDITOR-PARSE001` identifies only an authored discarded decimal integer or boolean literal; it
is parse-only, does not imply successful checking, and supplies no fix or
checked lint review. Ordinary compiler errors remain present. Parse failures
produce no advisory; helper failure or excess findings yields
`SPX-EDITOR-PARSE-UNAVAILABLE`. Helper stdout is capped during reading, stderr causes refusal, and the helper
identity is pinned and checked before and after each invocation. The helper and compiler must be trusted and
from matching source; this is not a sandbox or proof about rejected code.

For already-built matching dependencies, set `DEPS` to the private target's
`debug/deps`, `SEMAPRAX_RLIB` and `SERDE_JSON_RLIB` to their exact matching
rlib files, and `HELPER` to an external output path, then run:

```sh
rustc --edition=2021 scripts/editor_lsp/parse_advisory.rs \
  -L "dependency=$DEPS" --extern "semaprax=$SEMAPRAX_RLIB" \
  --extern "serde_json=$SERDE_JSON_RLIB" -o "$HELPER"
```
