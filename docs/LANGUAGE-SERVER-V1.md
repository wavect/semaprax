# Language server v1

Status: Implemented.

Audience: editor users and developers of editor adapters.

`semaprax lsp` is a language server in the installed compiler. It speaks the
Language Server Protocol 3.17 over standard input and output and takes no
arguments. Configure an editor to start it for `.spx` files:

```lua
-- Neovim 0.11
vim.lsp.config('semaprax', {
  cmd = { 'semaprax', 'lsp' }, filetypes = { 'semaprax' }, root_markers = { 'semaprax.toml' },
})
vim.lsp.enable('semaprax')
```

## Methods

| Method | Answer |
| --- | --- |
| `initialize`, `shutdown`, `exit` | The exit status is 0 after `shutdown` and 1 otherwise. |
| `textDocument/didOpen`, `didChange`, `didClose`, `didSave` | Each change carries the complete text. |
| `textDocument/publishDiagnostics` | The diagnostics of `semaprax check`, with their help after `help:` and [related locations](DIAGNOSTIC-WRITER-V1.md#related-locations) in `relatedInformation`. A burst of edits is checked once. A file or project without errors also shows the warnings of [`semaprax check --lint`](LINT-V1.md), with the same codes and texts. |
| `textDocument/codeAction` | A `quickfix` for each [`SPX-LINT001`, `SPX-LINT002`, `SPX-LINT003` and `SPX-LINT019`](LINT-V1.md) finding in the range that has a mechanical edit. |
| `textDocument/formatting` | One edit to canonical source with comments kept, as `semaprax fmt` writes it. |
| `textDocument/hover` | The declaration with its `@id`, effects and contracts, then its leading comments. |
| `textDocument/definition` | The declaration of a function, type, case, field, method, parameter or local name, or of a persistent ID in `@id("...")`. |
| `textDocument/references` | Every name of the function, method, type, case, field, parameter or local value under the cursor, in all listed sources. A quoted ID selects its declaration but is not in the answer. |
| `textDocument/prepareRename`, `rename` | The checked edits that give a declaration a new name. See [Rename](#rename). |
| `textDocument/documentSymbol` | Declarations with their members. `detail` holds the identity. |
| `textDocument/prepareCallHierarchy`, `callHierarchy/incomingCalls`, `outgoingCalls` | The function under the cursor, then its direct callers or the functions it calls, with the calls in the text of the caller. |
| `textDocument/prepareTypeHierarchy`, `typeHierarchy/supertypes`, `subtypes` | The class, record or protocol under the cursor. Above a class are its parent and the protocols it implements; below are its children. Below a protocol are the types that implement it. |

Positions count UTF-16 units. A position past the end of a line means the end
of that line. When the server projects an outline, references, rename edits,
call edges or diagnostics, it can collect the requested endpoints for each
source and translate them in one forward pass. The index lives only for that
request. The response retains its original order, including calls whose
ranges belong to a different file from the target.

Names resolve from the syntax tree, so hover and definition also work while
the program has type errors. They answer `null` while it has a syntax error.
The server collects distinct target module names once per lookup. For sources
over 256 bytes it can rule out an unrelated provider by lexing an explicit,
semicolon-terminated module header within the first 256 bytes. Uncertain
prefixes and possible matches still go through the ordinary parser. Only the
current file and matching providers get documentation tables. Whitespace or
comments around a dot in a module name have no effect on a successful match.

A method resolves by the declared class of its receiver, then by the parents of
that class. The server indexes the current document and its direct providers
for this lookup. At each step it resolves the parent in the declaring module,
including a type alias imported by stable ID. A nearer override wins. Missing,
ambiguous and cyclic links stop the search. As in a [checked
Project](CLASS-INHERITANCE-V1.md#in-a-project), an ancestor in another module
needs a direct import. The receiver declares its class when it is a parameter, a `let` with
a type, a `let` or an expression that constructs the class, a call of a function
in the module, or `super`. Any other receiver type is not inferred: that method,
and a field after `.`, resolves only when one declaration in the module and its
imports has the name. For any other name, such as the field of a loop row or a
field key, `definition` asks the checked project, if it has no errors.
A name from the standard library shows its library entry; its definition is its
`use` in the same file, because the package has no file to open.

With the initialization option `{"semaprax": {"typeDetail": true}}` a type
mismatch also shows the steps that set the expected type, as
[`check --type-detail`](TYPE-DETAIL-V1.md#the-detailed-mode) does.

## Hierarchies

The hierarchies answer from checked source and give `null` while the program has
errors. They resolve nothing of their own. Calls are the rows of
`semaprax check <manifest> --editor-project`, which the Python adapter reads, or
of [`editor-buffer symbols`](EDITOR-CALL-SITES-V1.md) for a single file. Types
are the [`editor-buffer hierarchy`](EDITOR-HIERARCHY-V1.md) projection of each
module; in a project a parent or child may be in another module.

Type requests use decoded declaration and import identities. Quoted prose in
a parsed module cannot add a type or block a lookup. A participating module
outside the projection still prevents an answer. If a project source cannot
be parsed within the projection limit, a possible quoted match still prevents
an answer. The server decodes bounded escape sequences and refuses ambiguous
quote boundaries for identities containing quotes.

After project admission and initial cursor resolution, the hierarchy projection
parses each bounded source at most once and builds at most one protocol fact
table per source. It may inspect modules without a matching identity. It drops
each syntax tree and table before moving on, keeping declaration spans, refused
identities and the selected type's direct neighbors for this request. Range
conversion scans each returned file at most once. No index survives an edit.

The bounds of those projections apply. A call hierarchy needs an `@id` on every
function and gives `null` for a program with function values or for a single file
with generic functions. For a standalone document the server reparses the
source after checking its symbols. It indexes whole declaration spans by
name start once for the request, using the first match as in the outline.
A missing span refuses the result. Project rows supply their own spans.
In a project of several files the hierarchy also shows class
methods, and a record as the caller of the functions in its invariant clauses.
A law is no caller, but the
cursor on the ID in `law contract "..."` selects the function. An item
stays valid after an edit, because it names the function by its identity.
A quick fix is applied to a copy first. It is offered only when the result passes
the check, its own finding is gone and every other finding is unchanged. The other
rules need a decision and have no quick fix. A project shows more findings here
than on the command line, which stops at 64.

## Rename

A rename needs a project without errors. The cursor is on a name of a function,
method, type, case or field that a listed source declares. The edits cover every
name with the declared spelling, the imports and uses in other files included.
An import with another alias keeps it. With the cursor on such an alias, or on
the alias of a package declaration, only this file changes.

The server applies the edits to a copy and checks the complete project. It
returns them only when every use of every declaration is what it was before.
Otherwise it answers with the reason as error -32803 and changes nothing. It also
refuses `main`, a new name that is no identifier, a name in a package, and a
method that overrides another one or is overridden. IDs and comments keep their
text. A parameter or local name changes in its scope only; a new name that
another value in scope would take over is refused, also where both texts check.
In `{ name }` of a pattern the cursor selects the field. A client that supports `documentChanges` gets the edits with the versions
of its open documents.

In a file outside a project, references cover functions and local names. Rename
covers local names, and functions, fields and cases within the
[editor profile](EDITOR-CALL-SITES-V1.md); types have no rename there. A project that the [occurrence proof](PROJECT-REFERENCES-V1.md) does
not cover, such as one with a native import, has references and renames of
functions but not of its types.

## Project files

A document below a folder the client opened (`rootUri` or `workspaceFolders`)
belongs to the nearest `semaprax.toml` that lists it. If a valid nested
manifest omits the document, the server continues up to the opened folder.
An unreadable or invalid manifest stops the search. Once a manifest lists
the document, errors in its sources or open buffers cannot send the request
to a parent project. The server checks the complete project with open
documents in place of their saved text and reports errors in every listed
source. If no manifest lists the document, the server checks it alone,
as `semaprax check <file>` does.

For a Project that runs as one joined program, the server uses the same
fallback as the CLI for diagnostics. It checks every listed source in
manifest order, substituting open text only for the corresponding Project
source. Package sources come from the checked dependency snapshot. Changes
to held inputs invalidate the check. An incomplete provider edit invalidates
advice on its open importers immediately. Joined warnings carry the original
source ranges and have no quick fixes. If the Project has more than 512
warnings, the server shows the first 511 and a notice on the requesting
document.

Local absolute URIs such as `file:/work/app.spx`, `file:///work/app.spx`
and `FILE://LOCALHOST/work/app.spx` identify the same path. The server
compares the scheme and localhost without ASCII case distinctions and
decodes path escapes once. It excludes remote authorities, queries, fragments,
network paths, backslashes and parent traversal from project lookup.
The client URI stays on locations and edits. Versioned edits carry the
version of the open document.

When two open URIs identify one listed path, or a listed document lacks
usable text, the server withholds project answers and edits. Close the extra
document or send a complete replacement for unusable text to resume.
Formatting and document symbols can still use a single available buffer.

The server reads the manifest, the sources it lists and, for a project with
package dependencies, the package files that `semaprax check` reads. It
refuses links to files and folders outside the opened folder. It writes no
file, starts no process and opens no connection. It does not replay law proofs:
use `semaprax check` or `semaprax verify` for a verdict on a protected project.

The server keeps the last two projects that passed: after a rename, the one
before and the one after it. Hierarchies, references, quick fixes and renames
use them until the manifest or a source text changes. The texts
are read and compared for each request. A project with package dependencies is checked
again each time, because its package files are not compared.

## Limits

| Input | Limit |
| --- | --- |
| Message | 8 MiB |
| Document | 1 MiB |
| Open documents | 256 |
| Diagnostics for each file | 512 |

A message over its limit or with invalid JSON gets an error response and the
session continues. That message may have been an edit, so the server stops
answering for open documents until their text arrives again. A document over
its limit gets a warning instead of a check.

Only a complete `Content-Length` field name, compared without ASCII case,
sets the byte length. Extension fields do not set it, even when they cross
a read boundary. The reader skips the remainder of a header line longer
than 1,024 bytes without retaining it. After a refused frame it can recover
a length after stray JSON punctuation in the first malformed header line.
An incorrect byte count can lose framing, so recovery is best effort.

Completion is not part of this version. The
[Python adapter](../scripts/editor_lsp/README.md) provides it from a source
checkout.

## Verification

`projections::language_server` drives the real binary through scripted
sessions: UTF-16 positions outside the basic plane, formatting, malformed and
oversized input, a project with unsaved changes, and the lint warnings of a file
and a project beside the output of `semaprax check --lint --json`. Its `names`
tests apply the edits of a rename and check the result. Its `hierarchy` tests
compare every function and class of one project with the editor projections, and
`scripts/editor_lsp/test_server_agreement_live.py` compares the call hierarchy
with the one of the Python adapter.
