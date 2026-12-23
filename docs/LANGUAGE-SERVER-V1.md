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
| `textDocument/codeAction` | A `quickfix` for each [`SPX-LINT001`, `SPX-LINT002` and `SPX-LINT003`](LINT-V1.md) finding in the range that has a mechanical edit. |
| `textDocument/formatting` | One edit to canonical source with comments kept, as `semaprax fmt` writes it. |
| `textDocument/hover` | The declaration with its `@id`, effects and contracts, then its leading comments. |
| `textDocument/definition` | The declaration of a function, type, case, field, method, parameter or local name, or of a persistent ID in `@id("...")`. |
| `textDocument/documentSymbol` | Declarations with their members. `detail` holds the identity. |

Positions count UTF-16 units. A position past the end of a line means the end
of that line.

Names resolve from the syntax tree, so hover and definition also work while
the program has type errors. They answer `null` while it has a syntax error.
The type of a receiver is not inferred: a field after `.` or a method resolves
only when one declaration in the module and its imports has that name.
A name from the standard library shows its library entry and has no location.

A quick fix is applied to a copy first. It is offered only when the result passes
the check, its own finding is gone and every other finding is unchanged. The other
rules need a decision and have no quick fix. A project shows more findings here
than on the command line, which stops at 64.

## Project files

A document below a folder the client opened (`rootUri` or `workspaceFolders`)
belongs to the nearest `semaprax.toml` that lists it. The server then checks
the complete project with the open documents in place of their saved text, and
reports errors in every listed source. All other documents are checked alone,
as `semaprax check <file>` does.

The server reads the manifest, the sources it lists and, for a project with
package dependencies, the package files that `semaprax check` reads. It
refuses links to files and folders outside the opened folder. It writes no
file, starts no process and opens no connection. It does not replay law proofs:
use `semaprax check` or `semaprax verify` for a verdict on a protected project.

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

Completion, references and rename are not part of this version.
The [Python adapter](../scripts/editor_lsp/README.md) provides them from a
source checkout.

## Verification

`projections::language_server` drives the real binary through scripted
sessions: UTF-16 positions outside the basic plane, formatting, malformed and
oversized input, a project with unsaved changes, and the lint warnings of a file
and a project beside the output of `semaprax check --lint --json`.
