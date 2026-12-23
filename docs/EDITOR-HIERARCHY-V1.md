# Checked hierarchy on an unsaved module

Status: Editor guide.

Audience: editor and language server developers.

Use `semaprax editor-buffer hierarchy <stable-id> <max-bytes>` to inspect
one static protocol, implementation, record, requirement, top-level
function or class. The CLI reads a standalone UTF-8 module from stdin.
The argument is an explicit declaration ID. Renaming a display name
does not change that ID.

The [static conformance example](STATIC-PROTOCOL-CONFORMANCE-V1.md)
declares `geometry.point`, `geometry.read-x` and an implementation
joining them. With that example in `geometry.spx`, use

```sh
semaprax editor-buffer hierarchy geometry.read-x 4096 < geometry.spx
semaprax editor-buffer hierarchy geometry.point 4096 < geometry.spx
semaprax editor-buffer hierarchy geometry.read-x.get 4096 < geometry.spx
semaprax editor-buffer hierarchy geometry.point.get 4096 < geometry.spx
```

The first two select the protocol and its receiver. The last two select
a requirement and the ordinary function bound to it. In this example all
four find the same binding. In larger modules the selected role matters.

| Selected declaration | Included relationships |
| --- | --- |
| Protocol | Every local implementation of that protocol, with all members |
| Record | Every local implementation using that receiver, with all members |
| Implementation | Only that implementation, with all members |
| Requirement | Only that method's bindings across all matching implementations |
| Top-level function | Only bindings to that function, including reuse by different protocols |
| Class | The direct parent, if present, and immediate children |

An unbound function or unused protocol returns its own node and an empty
implementation list. An isolated class has a null parent and no children.
For calls to a function use [checked call sites](EDITOR-CALL-SITES-V1.md).
For ancestors or descendants past one edge repeat the query at the returned
ID on the same bytes. [`semaprax lsp`](LANGUAGE-SERVER-V1.md#hierarchies)
answers type hierarchy requests from this projection.

## Response

Check the process status before reading stdout. A success is one JSON
line in the `semaprax.editor-buffer.v1` envelope. The operation is
`hierarchy`. The `source_sha256` string is `sha256:` followed by the
lowercase hex digest of the submitted bytes, including comments and line
endings. Discard results if the buffer changes.

The projection contains these fields.

| Field | Meaning |
| --- | --- |
| `schema` | `semaprax.hierarchy.v1` |
| `root` | Selected stable ID |
| `nodes` | Map from the selected and referenced IDs to `kind`, `name`, `start`, `end` |
| `parent` | Direct parent class ID or null |
| `children` | Direct child class IDs sorted by stable ID |
| `implementations` | Rows sorted by implementation ID |

Node kinds are `protocol`, `requirement`, `record`, `function`, `class`
and `implementation`. A named node's range is its exact declaration
name. An implementation has a null name and spans the `impl` keyword
through the closing brace. Each implementation row has `id`, `protocol`
and `receiver` stable IDs plus `members` sorted by requirement ID. Each
member supplies `method` and `function` IDs and a `start` and `end`
spanning its quoted binding through the semicolon. Every range is a
zero-based half-open UTF-8 byte interval. CRLF contributes two bytes.

## Admission and limits

The [renderer](../src/cli/editor_buffer/hierarchy.rs) requires the full
`static_protocol::facts` check, including HIR resolution, before using
the sorted binding inventory. It joins stable identities to the parser's
source spans. [Class parents](CLASS-INHERITANCE-V1.md) are verified local
named types. The renderer maps their names to their explicit class IDs.
Static bindings do not predict dynamic dispatch, imply runtime witness
tables or authorize execution, imports or edits. The frozen
`protocol-check` v1 projection is unchanged.

This standalone profile excludes module imports, host `interface` blocks,
agents and session protocols. Fields, variant cases and class methods
are outside its selector vocabulary. Every declaration in the six
selectable kinds requires a unique explicit ID, even when unrelated to
the selection. Limits are 256 KiB of input, 4,096 selectable declarations,
256 bytes per ID and 128 bytes per name. The underlying static conformance
and compiler bounds also apply.

The decimal output limit covers the entire envelope and final LF.
Missing or extra arguments, an empty or oversized selector or a limit
outside 1–16,777,216 exit 2. Invalid source or UTF-8, unavailable or
ambiguous identities, unsupported profiles and insufficient reply space
exit 1. Both classes of refusal leave stdout empty. Retry with a larger
budget if necessary. A successful answer is complete for the selected
role. The [focused tests](../tests/projections/editor_buffer/hierarchy.rs)
compare the binding rows against the checked facts, verify exact spans
and exercise source drift and byte boundaries.
