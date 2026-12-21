# Checked standalone local rename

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
