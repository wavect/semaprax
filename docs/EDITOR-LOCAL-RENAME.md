# Checked standalone local rename

Status: Command reference for checked local rename.

Audience: Editor integrators and compiler contributors.

`semaprax editor-buffer local-rename OFFSET [NAME]` reads a UTF-8 source buffer
from stdin and emits the ordinary `semaprax.editor-buffer.v1` envelope. OFFSET
is a zero-based UTF-8 byte offset inside a parameter or immutable local name.
The projection has `target` (revision-scoped checked value ID), `name`,
`replacement`, ascending half-open byte `edits`, and `candidate_sha256`. With
no NAME, replacement and candidate hash are null and the report is a prepare
preview. With NAME, the hash binds the entire resulting UTF-8 candidate.

The supported profile covers checked standalone functions with scalar or
string parameters and results, immutable lets, scalar and string literals,
places, operators, conditionals, blocks and direct monomorphic scalar calls.
The same traversal covers preconditions and postconditions. Call target
identities must also remain unchanged. Mutation,
closures, projections and other expressions are refused. The whole source must
fit the profile. Both original and renamed candidate are checked and resolved.
The ordered local declaration and reference identities must agree. This rejects
capture while permitting shadowing when identities remain unchanged. The new
name must be a different ASCII lower-case identifier of at most 128 bytes and
must pass the compiler. Input and candidate are limited to 1 MiB, and the
inventory to 32,768 sites and 128 expression levels.

This is a read-only preview. The editor must validate the source hash, spans,
selection and candidate hash and bind its edit to the current document version.
It grants no authority over files or later revisions. Unsupported input exits 1;
invalid command arguments exit 2.

## Read-only local navigation

`semaprax editor-buffer local-references OFFSET` takes exactly one unsigned
decimal byte offset. It reuses the checked standalone inventory above and
returns the source-bound v1 envelope with operation `local-references`.
The projection contains the checked value ID in `target`, its spelling in
`name`, and `sites` in ascending source order. Each site has half-open
`start` and `end` byte offsets and a boolean `declaration`. Exactly the
first site declares the value. No candidate or edit is produced. The same
1 MiB source and 32,768-site bounds apply, with a 16 MiB report limit.
Offsets outside a supported identifier and rejected sources exit 1 without
a report. Missing, malformed or extra arguments exit 2.

Standalone LSP definition, references and document highlights try this
projection after ordinary navigation misses. The server checks the exact
source digest, identity shape, spelling, ranges, selected occurrence and
declaration marker. The compiler owns resolution. References honor
`context.includeDeclaration`. Highlights distinguish the binding (write)
from its uses (read). The adapter retains its 256 KiB source and 8 MiB
frame limits. See the [compiler and live tests](../scripts/editor_lsp/test_local_references.py).

## Records and variants

`semaprax editor-buffer member-rename OFFSET [NAME]` accepts explicitly
identified record fields, variant cases and case payload fields with
explicit owners. A selection can be a declaration, a construction, a
projection or a pattern site recognized by [Semantic Patch v2](SEMANTIC-PATCH-V2.md).
The compiler probes up to eight same-spelling targets with fresh identifiers.
Exactly one checked plan must cover the selected identifier. The requested
rename must pass the same preflight and produce the same ranges. Collisions
and incomplete plans produce no edit.

Here `target` is the persistent member or case ID. Each row additionally has
`text`, null during preparation or the exact replacement on rename. For
example, renaming field `value` to `payload` changes the shorthand pattern
`Box { value }` to `Box { payload: value }`. The binding and references to
`value` remain unchanged. Replacement identifiers admit ASCII letters,
digits after the first character and underscores, up to 128 bytes.

Both previews use the standalone server's `textDocument/prepareRename`
and `textDocument/rename` routes with versioned `documentChanges`.
[Project function rename](EDITOR-PROJECT-RENAME.md) has separate rules
for imports and closed files.
