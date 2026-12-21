# Navigate a manifest project from an editor

Status: Editor guide.

Audience: editor and language server developers.

Give the [language server](../scripts/editor_lsp/README.md) an absolute
`--project` path to include closed sources in symbol search and navigation.
Use a trusted local compiler and an existing private scratch directory.

```sh
python3 -I -S -B "$REPO/scripts/editor_lsp/server.py" \
  --compiler "$SPX" --scratch "$SSD_TMP" \
  --project "$REPO/examples/calculator-project/semaprax.toml"
```

The host selects one manifest at launch. Use the standard LSP stdio
handshake. No project initialization option is needed. A configured
`semapraxModules` group requires a separate connection. Omitting
`--project` preserves the open-buffer mode.

The compiler reads the authenticated manifest and declared sources.
The server derives file URIs from those relative paths and the manifest's
parent directory. It never walks folders or opens a URI received over
JSON-RPC. A client cannot add sources through `rootUri`,
`workspaceFolders`, initialization options or watcher event paths.
Use the exact file URIs returned by the server, including percent escapes.
Alternate spellings remain distinct document keys. If an open buffer
uses another local spelling for a member, the server withholds project
results and edits until the conflicting buffer closes. Reopen using the
exact member URI to include unsaved changes.

The collision check compares absolute local `file:` paths with empty
authority or `localhost` against authenticated members. It decodes valid
percent escapes once and normalizes separators and dot segments. It
does no filesystem lookup, case folding, symlink resolution or Unicode
normalization. Remote authorities, nonempty queries or fragments and
malformed escapes stay outside this check.

## Explore the calculator without opening files

After `initialize` and `initialized`, send `workspace/symbol` with these
parameters.

```json
{"query":"calculator.add"}
```

The result names `add`, carries `calculator.add` in `containerName` and
points to the name in `src/core.spx`. Search matches a case-insensitive
substring of either the function name or its persistent ID. An empty
query lists declarations. The server lists project functions in URI and
source order, then matching symbols in other open standalone buffers,
up to 256 total. It emits a project declaration once even if its file
is also open.

Use the returned `location.uri` and `location.range.start` as
`textDocument.uri` and `position` in a `textDocument/references` request.
Set `context.includeDeclaration` to `false` to find the two calls in
`src/app.spx` and `src/tests.spx`. Set it to `true` to also receive the
provider declaration and both local import aliases. The server returns
all matching locations in URI and source order or an empty list above
1,024 locations. To obtain larger complete sets, supply an LSP
`partialResultToken`: the server emits arrays of up to 64 locations through
`$/progress` and ends with an empty result. It preflights every frame before
sending any progress, permits at most 32,768 locations and 8 MiB total, and
refuses stale snapshots or over-budget results. These limits apply to the
complete result, including project aliases when declarations are requested.
Closed documents have no editor version. Omit
`textDocument.version` when querying them.

`textDocument/definition` selects the provider from a declaration, import
alias or direct call. Selecting the quoted persistent ID in a declaration
or import resolves to the same target. Literal selectors do not add
duplicate references or workspace symbols. Owners and targets come
from checked compiler identities. Two functions named `add` can have
different callers. Ranges cover the exact identifier in the negotiated
UTF-8, UTF-16 or UTF-32 position encoding. UTF-32 counts Unicode scalars,
not grapheme clusters or terminal display cells.

Hover, document highlights and incoming and outgoing call hierarchy use
the same checked sites. An incoming edge groups a caller's repeated
calls and retains their ranges, including calls inside contracts.
Request a new hierarchy item after edits, reopens or project changes.
For incoming or outgoing calls, a `partialResultToken` streams complete
peer groups in `$/progress` arrays of at most 64 groups, followed by an
empty result. Repeated call ranges stay together in their peer group. The
server reauthenticates the snapshot and validates the whole supplied item,
preflights all frames, and refuses stale items or results exceeding 4,096
groups or 8 MiB total. Without a token the existing 256-group limit remains.
Append `--project-contracts` to [inspect provider signatures and exact
contract clauses](EDITOR-PROJECT-CONTRACTS.md) at a call or import.

## Signature help and argument hints

Use `textDocument/signatureHelp` inside the parentheses of a checked
direct call. Both the caller and provider may be closed. For example, in
the calculator's `src/app.spx`, place the cursor on `7` in
`add(multiply(6, 7), subtract(divide(4, 2), 2))`. The active signature
is `multiply(left: i64, right: i64) -> i64`, with active parameter 1
and documentation `calculator.multiply`. If an import uses an alias,
the label shows that alias and the documentation keeps the provider ID.
Calls with no arguments omit the active parameter.

Request `textDocument/inlayHint` with a document URI and a half-open
`range`. The server returns parameter labels such as `left:` and
`right:` in source order at argument starts inside that range. The
calculator expression above has eight hints across four calls. The
server omits the entire list if it would exceed 4,096 hints. Each range
uses the negotiated position encoding.

The [adapter](../scripts/editor_lsp/module_signatures.py) uses the
verified project inventory, including unsaved overlays. Both methods
require explicit scalar parameter and result types. Unsupported calls,
ambiguous angle brackets, trailing argument commas and stale or rejected
snapshots can yield no assistance. The server never guesses a target
from spelling. Neither method needs `--project-contracts`. See the
[live and snapshot tests](../scripts/editor_lsp/test_project_signatures.py)
for disk changes, version checks and nested calls.

## Checked callee completion

Open `src/app.spx` and request `textDocument/completion` on the name
`multiply` in the calculator expression above. The editor offers `add`,
`divide` and `subtract`. If an unsaved edit imports `add` as `plus` and
updates the call, the suggestion shows `plus` and the detail field still
identifies `calculator.add`. The provider can remain closed.

The [planner](../scripts/editor_lsp/project_completion.py) accepts a cursor
on the existing direct call name or immediately after it. It compares
explicit scalar parameter types in order and the result type, ignoring
parameter names. Only functions declared in the caller's file and aliases
already imported there are visible. The server considers at most 4,096
visible names and checks up to 16 matching alternatives in name order,
with a cumulative 4 MiB limit on candidate project source bytes.

Each proposed replacement passes a separate compiler check against the
complete project, including all open member overlays. The planner checks
the exact candidate source, preserved ID literals, shifted declarations
and imports, and the expected call inventory with just one new target.
Before returning suggestions it reauthenticates the disk base and checks
open member versions, generations and bytes. A rejected candidate can be
omitted. A stale base or substituted result discards the entire list.

Each item has one plain `textEdit` replacing only the callee name. Discard
suggestions after any edit or project change. Read the selected function's
contract before accepting it. A checked replacement can change the result
or violate a precondition at run time. The server never executes or writes
the candidate. See the [completion tests](../scripts/editor_lsp/test_project_completion.py)
for edit replay, shifted IDs and refusal cases.

## Completing a partial callee

Replace `multiply(6, 7)` in the open calculator with `mul(6, 7)`.
Invoke `textDocument/completion` immediately after `mul`. Even though
the current draft fails to resolve, the editor can offer `multiply`.
The edit replaces exactly the prefix token and preserves both arguments.
With `subtract` imported as `minus` in the saved file, `m(6, 7)` offers
both `minus` and `multiply` in name order. Each suggestion identifies
the target by its persistent ID.

The [planner](../scripts/editor_lsp/project_completion.py) needs the
entire nonempty identifier before an existing argument list. For a
rejected draft it considers only strict extensions of an unresolved
spelling from the saved file's local and imported names. The same
4,096-name, 16-trial and 4 MiB limits apply. It checks each suffix as
an insertion against every open overlay and requires the resulting
call to land at the exact token and target. An unsaved alias absent
from the saved inventory cannot seed a suggestion. The server rechecks
the disk base and open buffer generations before returning edits.

An incompatible call such as `mul(6)` or an unrelated project error can
leave the list empty. Navigation stays unavailable until a verified
edit arrives. The [live tests](../scripts/editor_lsp/test_project_arguments.py)
apply a choice and follow its definition to the closed provider.

## Missing scalar arguments

When an open member has a missing argument, place the cursor just after
the opening parenthesis or a comma, optionally after whitespace.
Use `textDocument/signatureHelp` to see the active parameter or
`textDocument/completion` to request one example insertion. In these
calculator examples `▏` marks the cursor and is absent from the source.

| Expression in the unsaved file | Example insertion | Active parameter |
| --- | --- | --- |
| `multiply(▏, 7)` | `0` | `left` |
| `multiply(▏)` | `0, 0` | `left` |
| `add(1, subtract(6, ▏` | `0))` | `right` |

The [argument planner](../scripts/editor_lsp/project_arguments.py) uses
the saved project's checked local names and import aliases to propose
scalar examples. It inserts the text at one zero-width range in memory
and rechecks the full project with **all** unsaved member changes.
The checked candidate must resolve the same function ID at that exact
callee token. Each inserted literal must begin at the expected argument
position and match the actual parameter type. The displayed signature
comes from that candidate, so it includes unsaved parameter names.
The server checks the disk revision and open member generations again
before replying. The rejected overlay remains unavailable for navigation
until the editor supplies a verified replacement.

The project profile admits direct calls with at most 32 explicit scalar
parameters and up to four missing closing parentheses. New aliases absent
from the saved project, ambiguous calls, surplus arguments, unrelated
errors and stale inputs can yield no answer. The suggested values are
placeholders. Review their meaning and preconditions before accepting an
edit. The [live tests](../scripts/editor_lsp/test_project_arguments.py)
apply a suggestion to an open buffer and verify navigation to its provider.

## Editing and rechecking

Every project lookup reauthenticates disk state through the local
compiler. `--if-revision` can confirm that a previously checked base is
still current. Failed authentication discards the cache. A new base
invalidates both the old disk result and the last edited result.

Open a member and change an import alias and its uses together. The
server submits the complete changed member bytes with the other unsaved
members in a single [revision-bound overlay](PROJECT-OVERLAY-V1.md).
The compiler must return exactly the expected ordered source set and
digests. A response can be reused for identical bytes on the same
reauthenticated base. Closing a buffer drops its overlay. No request
writes back to source or executes the selected program.

A rejected edit can produce project diagnostics. It has no navigation
graph. An out-of-sync member blocks project navigation until the editor
sends a newer full snapshot or closes it. A save or
`workspace/didChangeWatchedFiles` notification triggers a fresh check
of the configured manifest. The server ignores the event paths.
Pull clients can request diagnostics for closed members. Push clients
receive diagnostics for open buffers. To request a [checked function rename](EDITOR-PROJECT-RENAME.md),
enable versioned document changes. Either open every file that needs editing
or set `initializationOptions.semaprax.closedFileRename` to `true` for
checked edits to closed members. The initiating buffer must be open.
The server never applies edits itself and withholds project quick fixes.

## Keep a compiler open

Append `--project-session` to reuse a separate
[compiler process](EDITOR-PROJECT-SESSION-V1.md). The server starts it on
the first project request and rotates it before a frame or byte budget is
exhausted. Shutdown and connection loss release it. Each exchange has
a 30-second deadline. A transport or validation failure drops the session
and both local snapshots. A later request can start again.

If the compiler detects disk drift on a base poll, the server discards
both snapshots and requests one full reopen of the host-selected manifest.
A pending edit never follows that retry path. Request a new rename against
the changed project. No watcher event is needed to detect drift.

## Bounds and verification

The project manifest selects 2 to 16 ordinary source files. The standard
profile allows 256 KiB combined and 1 MiB per message. Append
`--project-wide` for [v2 snapshots](EDITOR-PROJECT-V1.md) with 2 MiB
combined and 8 MiB messages. Every member is limited to 256 KiB in both
profiles. Either profile can use one-shot or resident checking. Only
the host can select these switches at launch.
Navigation covers eligible local functions, imports and direct calls.
A project outside the compiler's supported inventory produces no
partial project result. In particular, a failed check never falls back
to the last successful set of references.

The [adapter](../scripts/editor_lsp/project.py) checks source digests,
ordered relative paths, name tokens, quoted identities, aliases, call
ownership and nonoverlapping byte spans before exposing locations.
[Boundary tests](../scripts/editor_lsp/test_project.py) exercise forged
receipts and stale reuse. [Live navigation tests](../scripts/editor_lsp/test_project_live.py)
cover an unopened project, an unsaved alias, blocked synchronization,
disk changes and both position encodings.
[Hierarchy and diagnostics tests](../scripts/editor_lsp/test_project_relations.py)
cover contract calls, stale items and changes to closed providers.
